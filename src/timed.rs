// Timed tasks (28 Dec 2026; the owner on schedules: "absolutely a great addition, and need to make sure architects can dole out
// schedules to workers in projects"). A task, a time (when.rs), and a place: a chat, a new chat each time, or a project, whose architect
// hands it to the role it is for. When it is due, Vabrik writes it into that place as a message, and everything after that is an ordinary
// turn: the same rights, cards, rules, checks for secrets, and the same folders that stay on this PC. The Schedules page, /schedule, the
// page of phone and terminal and the models' tool `schedule` all come here.
//
// What is fixed (docs/SECURITY.md, rule 31):
//   - a task has the rights that its chat or project has at the moment it starts, never those from when it was planned.
//   - what a model planned goes in by itself only where that model may work without asking (Auto, Auto+); else the owner is asked. It is
//     shown in the chat with Undo. A model changes nothing that the owner planned, and a run that was started by the clock plans nothing.
//   - its message is never taken for the owner's own words: nothing is remembered or made a rule because it "said" so.
//   - never closer than 15 minutes, never two runs of one task at once, at most 20 that models planned in one chat or project; three
//     failed runs in a row stop it, and one that goes on for three hours is stopped.
use crate::core::{LiveKind, Shared};
use crate::freedom::Freedom;
use crate::projects::one_line;
use crate::toolbox::{Answer, Here, Part, Tool};
use crate::util::*;
use crate::when::{near, read, When};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const NAME: &str = "schedule";
/// what stands before the task in the message, so that the model knows it is the clock that speaks
const MARK: &str = "(Vabrik: timed task ";
const TASK: usize = 4_000;
/// what is kept of the runs that are over
const RUNS: usize = 20;
/// a start that is this late was missed: the PC was off, or Vabrik was closed
const LATE: u64 = 10 * 60_000;
const LONGEST: u64 = 3 * 3_600_000;
const FAILS: u64 = 3;
const BY_MODELS: usize = 20;
const MOST: usize = 200;
/// "leave out when more than this much of the week's plan is used", as it stands at first
pub const WEEK: u64 = 80;

pub const TOOL: Tool = Tool {
    name: NAME,
    label: "Schedules",
    about: "Plan work for later, once or again and again. At that time Vabrik sends the task here as a message and you do it then. Only when the user wants something later or regularly, or the project needs it. do=list shows what is planned here.",
    parts: &[
        Part { name: "do", kind: "string", about: "add is the usual one; the others need id, but for list", must: false, only: &["add", "list", "pause", "go_on", "remove"] },
        Part { name: "when", kind: "string", about: "every weekday at 9; every 2 hours; tomorrow at 14:30; on the 1st of every month at 8; after task t-12", must: false, only: &[] },
        Part { name: "task", kind: "string", about: "What to do then, complete: whoever reads it knows only this", must: false, only: &[] },
        Part { name: "name", kind: "string", about: "A few words for the user's list", must: false, only: &[] },
        Part { name: "role", kind: "string", about: "In a project: the role that gets it", must: false, only: &[] },
        Part { name: "id", kind: "string", about: "Which one, like s3", must: false, only: &[] },
    ],
    writes: "Plans a task for later",
    fits: |_: &Here| false,
    run: |_: &Value, _: &Here| -> Result<Answer, String> { Err("Only a chat's own model and a project's architect can plan. Say in your report what should be planned.".into()) },
};

// ------------------------------------------------------------------------------------------------ where they lie

fn file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("schedules.json")
}
static BOOK: Mutex<()> = Mutex::new(());
fn load(cfg: &Config) -> Value {
    let mut v = read_json(&file(cfg)).filter(|v| v["list"].is_array()).unwrap_or_else(|| json!({"n": 0, "paused": false, "list": []}));
    crate::gemini::tidy(&mut v);
    v
}
fn change<T>(cfg: &Config, f: impl FnOnce(&mut Value) -> T) -> T {
    let _one = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load(cfg);
    let was = v.clone();
    let r = f(&mut v);
    if v != was {
        let _ = std::fs::create_dir_all(&cfg.state_dir);
        let _ = crate::store::write_json(&file(cfg), &v);
    }
    r
}
fn row<'a>(v: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    v["list"].as_array_mut()?.iter_mut().find(|x| str_of(x, "id") == id)
}
fn when_of(x: &Value) -> Option<When> {
    When::from_json(&x["when"])
}
fn on(x: &Value) -> bool {
    x["on"] == json!(true)
}
/// one run is over: into the list of them, and what follows from how it went
fn over(x: &mut Value, how: &str, why: &str, now: u64) {
    let r = x["running"].take();
    let at = r["at"].as_u64().unwrap_or(now);
    if !x["runs"].is_array() {
        x["runs"] = json!([]);
    }
    let l = x["runs"].as_array_mut().unwrap();
    l.push(json!({"at": at, "end": now, "sid": r["sid"], "how": how, "why": why}));
    let n = l.len();
    l.drain(..n.saturating_sub(RUNS));
    match how {
        "done" => x["fails"] = json!(0),
        "failed" => x["fails"] = json!(x["fails"].as_u64().unwrap_or(0) + 1),
        _ => {}
    }
    if x["fails"].as_u64().unwrap_or(0) >= FAILS && on(x) {
        (x["on"], x["why"]) = (json!(false), json!(format!("Paused: it failed {} times in a row. {}", FAILS, why)));
    }
    // (started by hand before its time, a single one still has that time ahead)
    let ahead = match when_of(x) {
        Some(When::After(_)) => x["last"].is_null(),
        _ => x["next"].as_u64().is_some_and(|t| t > now),
    };
    if when_of(x).is_none_or(|w| !w.again() && !ahead) {
        x["on"] = json!(false);
    }
}

// ------------------------------------------------------------------------------------------------ its message

fn message(x: &Value, now: u64) -> String {
    let by = if x["by"] == json!("owner") { "the owner".to_string() } else { format!("{} in an earlier turn", str_of(x, "by")) };
    let role = x["to"]["role"].as_str().map(|r| format!(" It is for the role {}: hand it over, and check what comes back.", r)).unwrap_or_default();
    let w = when_of(x).map(|w| w.say(now)).unwrap_or_default();
    format!("{}{}, \"{}\": {}. Planned by {}; nobody may be at the PC now.{})\n\n{}", MARK, str_of(x, "id"), str_of(x, "name"), w, by, role, str_of(x, "task"))
}
/// a message that stands in a chat's queue this long while nothing runs there will not go out by itself
const STUCK: u64 = 20_000;
/// does this row of a plan say something about that model? ("Extra usage" is what may be bought on top, and "This week, Opus" is about Opus)
fn counts(row: &str, model: &str) -> bool {
    !row.starts_with("Extra") && row.split_once(", ").is_none_or(|(_, m)| model.is_empty() || model.to_lowercase().contains(&m.to_lowercase()))
}
/// a message without what stands in front of a timed task
pub fn said(text: &str) -> &str {
    if !text.starts_with(MARK) {
        return text;
    }
    text.split_once(")\n\n").map_or(text, |x| x.1)
}
/// was this message written by the clock? Then which task, and when it comes: ("s3", "Every weekday at 9:00"). (Other notes of Vabrik's may
/// stand before it)
pub fn marked(text: &str) -> Option<(String, String)> {
    let at = if text.starts_with(MARK) { 0 } else { text.find(&format!("\n{}", MARK))? + 1 };
    let t = text[at + MARK.len()..].split_once(")\n\n")?.0;
    let (id, t) = t.split_once(", \"")?;
    let when = t.split_once("\": ")?.1.split(". Planned by ").next()?;
    Some((id.into(), when.into()))
}
/// the clock's, and planned by a model
pub fn by_model(text: &str) -> bool {
    marked(text).is_some() && text.split_once(". Planned by ").is_some_and(|t| !t.1.starts_with("the owner; "))
}
/// a message for the screens: that it was the clock's, and which time
pub fn dress(text: &str, e: &mut Value) {
    if let Some(s) = sent(text) {
        e["sent"] = json!(s);
    }
}
/// a message that nobody typed: who sent it, as the line above it says
pub fn sent(text: &str) -> Option<String> {
    marked(text).map(|x| format!("Sent by a schedule: {}", x.1)).or_else(|| crate::pause::marked(text).then(|| "Sent by Vabrik: the project goes on after its pause".into())).or_else(|| crate::abreast::marked(text).then(|| "Sent by Vabrik: what the team brings".into())).or_else(|| crate::pullfix::marked(text).map(|n| format!("Sent by Vabrik: pull request {} needs a repair", n))).or_else(|| crate::hooks::marked(text).map(|c| format!("Sent by Vabrik: your hook \"{}\" failed", c)))
}
/// is the newest message in this chat one of the clock's?
pub(crate) fn by_the_clock(file: &Path) -> bool {
    crate::chats::file_msgs(file).iter().rev().find(|m| m["role"] == json!("user")).is_some_and(|m| marked(&text_of(&m["content"])).is_some())
}
/// what the tool gave back when it planned something: (number, time, name), for the chat's card with Undo
pub fn kept(tool: &str, args: &Value, result: &str) -> Option<(String, String, String)> {
    if !matches!(tool.rsplit("__").next(), Some(NAME)) || !matches!(args["do"].as_str(), None | Some("" | "add")) {
        return None;
    }
    let t = result.strip_prefix("Planned as ")?;
    let (id, t) = t.split_once(", \"")?;
    let (name, t) = t.split_once("\": ")?;
    Some((id.into(), t.split(". ").next()?.trim_end_matches('.').into(), name.into()))
}

// ------------------------------------------------------------------------------------------------ planning

/// the first words of a task, as its name
fn name_for(name: &str, task: &str) -> String {
    let t = if name.trim().is_empty() { task.lines().find(|l| !l.trim().is_empty()).unwrap_or("") } else { name };
    one_line(t, 60).replace('"', "'")
}
static TICKS: AtomicBool = AtomicBool::new(false);
static FIRST: Mutex<Option<PathBuf>> = Mutex::new(None);

impl Shared {
    fn timed_said(&self) {
        self.emit(json!({"t": "timed"}));
    }
    /// a new one. `to`: {"chat": id} | {"fresh": {cwd, model, thinking, free}} | {"pid", "role", "sid"}
    pub fn timed_add(&self, by: &str, to: Value, w: &When, task: &str, name: &str, missed: bool, week: Option<u64>) -> Result<Value, String> {
        let task: String = task.trim().chars().take(TASK + 1).collect();
        if task.is_empty() {
            return Err("Write what is to be done at that time.".into());
        }
        if task.chars().count() > TASK {
            return Err(format!("The task is too long: at most {} letters. Put the rest into a file and name it.", TASK));
        }
        let now = now_ms();
        if let Some(e) = w.wrong(now) {
            return Err(e);
        }
        self.timed_fits(&to, w)?;
        let place = |t: &Value| (t["pid"].clone(), if t["pid"].is_string() { Value::Null } else { t["chat"].clone() });
        let x = change(&self.cfg, |v| {
            let l = v["list"].as_array().cloned().unwrap_or_default();
            if l.len() >= MOST {
                return Err(format!("{} tasks are planned already. Delete one first.", MOST));
            }
            if by != "owner" && l.iter().filter(|x| on(x) && x["by"] != json!("owner") && place(&x["to"]) == place(&to)).count() >= BY_MODELS {
                return Err(format!("Models have {} tasks planned here already. Remove one first.", BY_MODELS));
            }
            let n = v["n"].as_u64().unwrap_or(0) + 1;
            v["n"] = json!(n);
            let x = json!({"id": format!("s{}", n), "name": name_for(name, &task), "task": task, "when": w.to_json(), "to": to, "missed": missed, "week": week, "on": true, "by": by,
                "made": now, "next": w.next(now, None), "last": null, "running": null, "runs": [], "fails": 0, "why": null});
            v["list"].as_array_mut().unwrap().push(x.clone());
            Ok(x)
        })?;
        self.timed_said();
        Ok(x)
    }
    /// is the place still there, and does the time fit it?
    fn timed_fits(&self, to: &Value, w: &When) -> Result<(), String> {
        if let Some(p) = to["pid"].as_str() {
            let rec = self.lock().projects.recs.get(p).cloned().ok_or("That project is not there any more.")?;
            if let Some(r) = to["role"].as_str().filter(|r| !rec["roster"].as_array().is_some_and(|l| l.iter().any(|x| str_of(x, "name").eq_ignore_ascii_case(r)))) {
                return Err(format!("The team has no role \"{}\".", r));
            }
            if let When::After(t) = w {
                if !rec["board"].as_array().is_some_and(|l| l.iter().any(|x| str_of(x, "id") == t)) {
                    return Err(format!("The board has no task {}.", t));
                }
            }
            return Ok(());
        }
        if matches!(w, When::After(_)) {
            return Err("\"After a task\" is for a project: it means a task on its board.".into());
        }
        match to["chat"].as_str() {
            Some(c) if self.chat_row(c).is_none() => Err("Send a first message in this chat, then plan something in it.".into()),
            _ => Ok(()),
        }
    }
    /// what the owner changed: any of {name, task, when (words), missed, week, on}
    pub fn timed_set(&self, id: &str, p: &Value) -> Result<(), String> {
        let now = now_ms();
        let w = p["when"].as_str().map(|t| read(t, now)).transpose()?;
        let to = load(&self.cfg)["list"].as_array().and_then(|l| l.iter().find(|x| str_of(x, "id") == id)).map(|x| x["to"].clone()).ok_or("That task is not planned any more.")?;
        if let Some(w) = &w {
            self.timed_fits(&to, w)?;
        }
        if p["task"].as_str().is_some_and(|t| t.trim().is_empty()) {
            return Err("Write what is to be done at that time.".into());
        }
        change(&self.cfg, |v| {
            let x = row(v, id).ok_or("That task is not planned any more.")?;
            for k in ["missed", "week"] {
                if !p[k].is_null() || k == "week" && p.get(k).is_some() {
                    x[k] = p[k].clone();
                }
            }
            if let Some(t) = p["task"].as_str() {
                x["task"] = json!(t.trim().chars().take(TASK).collect::<String>());
            }
            if p["name"].is_string() || p["task"].is_string() {
                x["name"] = json!(name_for(p["name"].as_str().unwrap_or(""), str_of(x, "task")));
            }
            if let Some(w) = &w {
                (x["when"], x["next"], x["last"]) = (w.to_json(), json!(w.next(now, None)), Value::Null);
            }
            if let Some(o) = p["on"].as_bool() {
                if o {
                    let w = when_of(x).ok_or("Its time cannot be read any more. Set it again.")?;
                    if let Some(e) = w.wrong(now) {
                        return Err(format!("{} Give it a new time.", e));
                    }
                    (x["next"], x["fails"]) = (json!(w.next(now, x["last"].as_u64().filter(|_| w.again()))), json!(0));
                    // (one that waits for a task of the board starts as long as it never did)
                    if matches!(w, When::After(_)) {
                        x["last"] = Value::Null;
                    }
                }
                (x["on"], x["why"]) = (json!(o), Value::Null);
            }
            Ok::<(), String>(())
        })?;
        self.timed_said();
        Ok(())
    }
    pub fn timed_drop(&self, id: &str) -> Result<(), String> {
        let n = change(&self.cfg, |v| {
            let l = v["list"].as_array_mut()?;
            let n = l.len();
            l.retain(|x| str_of(x, "id") != id);
            (l.len() < n).then_some(())
        });
        self.timed_said();
        n.ok_or("That task is not planned any more.".into())
    }
    /// all at once: nothing starts by the clock until it is switched back. (What was due meanwhile was missed)
    pub fn timed_pause(&self, p: bool) {
        change(&self.cfg, |v| v["paused"] = json!(p));
        self.timed_said();
    }
    /// now, whatever the clock says; its times stay as they are
    pub fn timed_run(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let x = change(&self.cfg, |v| {
            let x = row(v, id).ok_or("That task is not planned any more.")?;
            if x["running"].is_object() {
                return Err("It is at work now.".to_string());
            }
            x["running"] = json!({"at": now_ms()});
            Ok(x.clone())
        })?;
        self.timed_said();
        let me = self.clone();
        std::thread::spawn(move || me.timed_go(&x, false));
        Ok(())
    }
    /// where it goes, in words
    fn timed_place(&self, to: &Value) -> String {
        let title = |s: &str| { let t = self.lock().index["titles"][s].as_str().unwrap_or("").to_string(); if t.is_empty() { "a chat".into() } else { t } };
        if let Some(p) = to["pid"].as_str() {
            let n = self.lock().projects.recs.get(p).map(|r| str_of(r, "name").to_string()).unwrap_or_else(|| "a project that is gone".into());
            return to["role"].as_str().map_or_else(|| format!("Project {}", n), |r| format!("Project {}, for {}", n, r));
        }
        match to["chat"].as_str() {
            Some(c) => format!("In the chat \"{}\"", title(c)),
            None => format!("A new chat each time, {}", crate::ui::convo::place(&self.cfg.workspace, str_of(&to["fresh"], "cwd"))),
        }
    }
    /// for every screen: {paused, list}. `of`: only those of this chat or project
    pub fn timed_view(&self, of: Option<&str>) -> Value {
        let (v, now) = (load(&self.cfg), now_ms());
        let mut l: Vec<Value> = v["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| of.is_none_or(|o| x["to"]["pid"] == json!(o) || x["to"]["chat"] == json!(o)))
            .map(|x| {
                let mut o = x.clone();
                o["say"] = json!(when_of(x).map(|w| w.say(now)));
                o["soon"] = json!(x["next"].as_u64().filter(|_| on(x)).map(|t| near(t.max(now), now)));
                o["place"] = json!(self.timed_place(&x["to"]));
                for r in o["runs"].as_array_mut().into_iter().flatten() {
                    r["was"] = json!(near(r["at"].as_u64().unwrap_or(0), now));
                }
                o
            })
            .collect();
        // the next one first; what is off or done stands below, the newest first
        l.sort_by_key(|x| (!on(x) && !x["running"].is_object(), x["next"].as_u64().unwrap_or(u64::MAX), std::cmp::Reverse(x["made"].as_u64())));
        json!({"paused": v["paused"] == json!(true), "list": l})
    }

    /// (the self-test: as a file of before would be)
    pub(crate) fn timed_change_for_test(&self, id: &str, f: impl FnOnce(&mut Value)) {
        change(&self.cfg, |v| row(v, id).map(f));
    }

    // -------------------------------------------------------------------------------------------- the clock

    /// every few seconds: what is due starts, and what ran is looked after
    pub fn timed_tick(self: &Arc<Self>) {
        if TICKS.swap(true, Ordering::SeqCst) {
            return;
        }
        let first = { let mut f = FIRST.lock().unwrap_or_else(|e| e.into_inner()); let n = f.as_ref() != Some(&self.cfg.state_dir); *f = Some(self.cfg.state_dir.clone()); n };
        self.timed_look(first, now_ms());
        TICKS.store(false, Ordering::SeqCst);
    }
    pub(crate) fn timed_look(self: &Arc<Self>, first: bool, now: u64) {
        let v = load(&self.cfg);
        let all: Vec<Value> = v["list"].as_array().cloned().unwrap_or_default();
        if all.iter().all(|x| !on(x) && !x["running"].is_object()) {
            return;
        }
        let mut said = false;
        for x in &all {
            let id = str_of(x, "id");
            let mut over_now = false;
            if x["running"].is_object() {
                let end = if first { Some(("failed", "Vabrik was closed while it worked.".to_string())) } else { self.timed_state(x, now) };
                if let Some((how, why)) = end {
                    change(&self.cfg, |v| row(v, id).filter(|r| r["running"] == x["running"]).map(|r| over(r, how, &why, now)));
                    (said, over_now) = (true, true);
                }
            }
            let Some(w) = when_of(x).filter(|_| on(x)) else { continue };
            let due = match &w {
                When::After(t) => {
                    let st = self.lock().projects.recs.get(str_of(&x["to"], "pid")).and_then(|r| r["board"].as_array()?.iter().find(|b| str_of(b, "id") == t).map(|b| str_of(b, "status").to_string()));
                    st.as_deref() == Some("done") && x["last"].is_null()
                }
                _ => x["next"].as_u64().is_some_and(|t| t <= now),
            };
            // (in a paused project it waits, and starts once when the project goes on: pause.rs)
            if !due || self.timed_project(&x["to"]).is_some_and(|p| self.project_paused(&p)) {
                continue;
            }
            let late = x["next"].as_u64().is_some_and(|t| now - t > LATE);
            let no = if v["paused"] == json!(true) {
                Some("Everything timed was paused.")
            } else if late && x["missed"] != json!(true) {
                Some("The PC was off, or Vabrik was closed.")
            } else if x["running"].is_object() && !over_now {
                Some("The run before it was still at work.")
            } else {
                None
            };
            let go = change(&self.cfg, |v| {
                let r = row(v, id).filter(|r| on(r) && r["next"] == x["next"] && r["last"] == x["last"])?;
                (r["last"], r["next"]) = (json!(now), json!(w.next(now, Some(now))));
                if let Some(why) = no {
                    let ran = r["running"].take();
                    over(r, "left out", why, now);
                    r["running"] = ran;
                    return None;
                }
                r["running"] = json!({"at": now});
                Some(r.clone())
            });
            said = true;
            if let Some(x) = go {
                let me = self.clone();
                std::thread::spawn(move || me.timed_go(&x, true));
            }
        }
        if said {
            self.timed_said();
        }
    }
    /// the project a planned task belongs to
    fn timed_project(&self, to: &Value) -> Option<String> {
        to["pid"].as_str().map(String::from).or_else(|| self.chat_row(to["chat"].as_str()?)?["project"].as_str().map(String::from))
    }
    /// a project goes on after `ms` of pause: its running tasks have that much longer, and what came due meanwhile is due now
    pub(crate) fn timed_rested(&self, pid: &str, ms: u64, now: u64) {
        let all: Vec<Value> = load(&self.cfg)["list"].as_array().cloned().unwrap_or_default();
        let mine: Vec<String> = all.iter().filter(|x| self.timed_project(&x["to"]).as_deref() == Some(pid) || self.timed_project(&json!({"chat": x["running"]["sid"]})).as_deref() == Some(pid)).map(|x| str_of(x, "id").to_string()).collect();
        change(&self.cfg, |v| {
            for id in &mine {
                let Some(r) = row(v, id) else { continue };
                if let Some(at) = r["running"]["at"].as_u64() {
                    r["running"]["at"] = json!((at + ms).min(now));
                }
                if on(r) && r["next"].as_u64().is_some_and(|t| t < now) {
                    r["next"] = json!(now);
                }
            }
        });
    }
    /// how a run that was sent stands: None, it is still at work
    fn timed_state(self: &Arc<Self>, x: &Value, now: u64) -> Option<(&'static str, String)> {
        let r = &x["running"];
        let (at, sid) = (r["at"].as_u64().unwrap_or(0), str_of(r, "sid"));
        if r["sent"] != json!(true) {
            return None;
        }
        let Some(chat) = self.chat_row(sid) else { return Some(("failed", "Its chat was deleted.".into())) };
        let mark = format!("{}{},", MARK, str_of(x, "id"));
        let (busy, asks, err, stuck) = {
            let c = self.lock();
            let l = c.by_sid.get(sid).and_then(|l| c.lives.get(l));
            let i = &c.index["chats"][sid];
            let queued = i["queue"].as_array().into_iter().flatten().any(|q| str_of(q, "text").contains(&mark));
            if i["waiting"]["failed"] == json!(true) {
                return Some(("failed", str_of(&i["waiting"], "why").into()));
            }
            let moves = crate::queue::at_work(&c, sid) || crate::abreast::owes(&c, sid) || i["waiting"].is_object();
            (moves || queued, l.is_some_and(|l| !l.pending.is_empty()), l.and_then(|l| l.error.clone()), queued && !moves)
        };
        if busy {
            // (and a paused project's time does not count: timed_rested moves its beginning)
            if self.timed_project(&json!({"chat": sid})).is_some_and(|p| self.project_paused(&p)) {
                return None;
            }
            // (it waits behind a turn that was stopped or failed, and nothing goes on there by itself: it would wait for ever)
            if stuck {
                match r["stuck"].as_u64() {
                    Some(t) if now.saturating_sub(t) >= STUCK => {
                        self.timed_unqueue(sid, &mark);
                        return Some(("failed", "The turn before it in that chat was stopped or failed, so it never began.".into()));
                    }
                    Some(_) => {}
                    None => _ = change(&self.cfg, |v| row(v, str_of(x, "id")).map(|r| r["running"]["stuck"] = json!(now))),
                }
                return None;
            }
            // (while a card waits for the owner it costs nothing)
            if now.saturating_sub(at) > LONGEST && !asks && by_the_clock(Path::new(str_of(&chat, "file"))) {
                let _ = self.session_abort(sid);
                return Some(("stopped", "It worked for three hours.".into()));
            }
            return None;
        }
        let last = crate::chats::file_msgs(Path::new(str_of(&chat, "file"))).into_iter().rev().find(|m| m["role"] == json!("assistant") && m["timestamp"].as_u64().is_none_or(|t| t + 1000 >= at));
        match (err, last.as_ref().map(|m| str_of(m, "stopReason"))) {
            (Some(e), _) => Some(("failed", one_line(&e, 200))),
            // ("Right away" cut it off: it goes on when the project does. pause.rs)
            (_, Some("aborted")) if self.timed_project(&json!({"chat": sid})).is_some_and(|p| self.project_paused(&p)) => None,
            (_, Some("aborted")) => Some(("stopped", "It was stopped.".into())),
            (_, Some("error")) => Some(("failed", last.map(|m| one_line(str_of(&m, "errorMessage"), 200)).filter(|t| !t.is_empty()).unwrap_or("The model gave no answer.".into()))),
            (_, Some(_)) => Some(("done", String::new())),
            _ => Some(("failed", "The model gave no answer.".into())),
        }
    }
    /// its message is taken out of the chat's queue again
    fn timed_unqueue(self: &Arc<Self>, sid: &str, mark: &str) {
        let l: Vec<String> = self.lock().index["chats"][sid]["queue"].as_array().into_iter().flatten().filter(|q| str_of(q, "text").contains(mark)).map(|q| str_of(q, "id").to_string()).collect();
        for q in l {
            let _ = self.queue_take(sid, &q);
        }
    }
    /// is more of the plan used than the owner wants for this? (the model that would answer)
    fn timed_full(self: &Arc<Self>, sid: Option<&str>, to: &Value, week: Option<u64>) -> Option<String> {
        let model = match sid {
            Some(s) => self.chat_pick(s).model,
            None => to["fresh"]["model"].clone(),
        };
        let maker = str_of(&model, "provider").to_string();
        if !crate::plans::MAKERS.contains(&maker.as_str()) {
            return None;
        }
        // (a test looks at what it wrote itself)
        let v = if self.cfg.test_mode { self.plans_view() } else { self.plans_look(600_000) };
        // (of the account that would answer: accounts.rs)
        let rec = to["pid"].as_str().and_then(|p| self.lock().projects.recs.get(p).cloned()).unwrap_or_default();
        let v = crate::accounts::plans_as(v, &sid.map_or_else(|| self.account_of(&rec), |s| self.account_of_chat(s)));
        let rows = v["list"].as_array()?.iter().find(|m| str_of(m, "maker") == maker)?["rows"].as_array()?.clone();
        let name = crate::projects::provider_name(&maker);
        rows.iter().filter(|r| counts(str_of(r, "t"), str_of(&model, "id"))).find_map(|r| {
            let (t, used) = (str_of(r, "t"), r["used"].as_f64().unwrap_or(0.0));
            if t.starts_with(crate::plans::WEEK) {
                return week.filter(|w| used >= *w as f64).map(|w| format!("{}: {:.0}% of this week's limit is used, and it starts only below {}%.", name, used, w));
            }
            (used >= 99.0).then(|| format!("{}: the {} limit is used up.", name, t.to_lowercase()))
        })
    }
    /// one start, on a thread of its own: the place is found, and the task goes there as a message. `clock`: not by the owner's hand
    fn timed_go(self: &Arc<Self>, x: &Value, clock: bool) {
        let id = str_of(x, "id");
        let end = |how: &str, why: String| {
            change(&self.cfg, |v| row(v, id).map(|r| over(r, how, &why, now_ms())));
            self.timed_said();
        };
        let to = &x["to"];
        let mut sid = to["chat"].as_str().map(String::from);
        if let Some(p) = to["pid"].as_str() {
            let Some(rec) = self.lock().projects.recs.get(p).cloned() else {
                change(&self.cfg, |v| row(v, id).map(|r| r["on"] = json!(false)));
                return end("failed", "The project is not there any more.".into());
            };
            // the architect's chat it was planned in, else the newest one, else a new one
            let there = |s: &str| self.chat_row(s).is_some_and(|r| r["archived"] != json!(true));
            let l: Vec<&str> = rec["sessions"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            sid = to["sid"].as_str().filter(|s| l.contains(s) && there(s)).or_else(|| l.iter().rev().copied().find(|s| there(s))).map(String::from);
        } else if let Some(c) = &sid {
            if self.chat_row(c).is_none() {
                change(&self.cfg, |v| row(v, id).map(|r| r["on"] = json!(false)));
                return end("failed", "Its chat was deleted.".into());
            }
        }
        if let Some(why) = Some(x["week"].as_u64()).filter(|_| clock).and_then(|w| self.timed_full(sid.as_deref(), to, w)) {
            // (it was to run once, and will not: a grey line on the Schedules page is not enough)
            if when_of(x).is_some_and(|w| !w.again()) {
                self.emit(json!({"t": "notice", "sid": sid, "level": "warn", "text": format!("The planned task \"{}\" was not started. {} Give it a new time on the Schedules page.", str_of(x, "name"), why)}));
            }
            return end("left out", why);
        }
        // (a message there would be the answer to what the model asked)
        if sid.as_deref().is_some_and(|s| { let c = self.lock(); c.by_sid.get(s).and_then(|l| c.lives.get(l)).is_some_and(|l| !l.pending.is_empty()) }) {
            return end("left out", "Something in that chat still waits for you.".into());
        }
        let sid = match sid {
            Some(s) => Ok(s),
            None => match to["pid"].as_str() {
                Some(p) => self.chat_new(Some(p), None, None, None, None),
                None => {
                    let f = &to["fresh"];
                    let last = self.lock().index["last"].clone();
                    let r = self.chat_new(None, f["cwd"].as_str(), Some(&f["model"]).filter(|m| m.is_object()), f["thinking"].as_str(), f["free"].as_str().and_then(Freedom::from_word));
                    // (what the owner's next chat begins with is not for the clock to change)
                    let mut c = self.lock();
                    c.index["last"] = last;
                    self.save_index(&c);
                    r
                }
            },
        };
        let sid = match sid {
            Ok(s) => s,
            Err(e) => return end("failed", e),
        };
        if to["chat"].is_null() && to["pid"].is_null() {
            self.session_rename(&sid, str_of(x, "name"));
        }
        change(&self.cfg, |v| row(v, id).map(|r| r["running"] = json!({"at": now_ms(), "sid": sid})));
        match self.chat_send(&sid, &message(x, now_ms()), &[]) {
            Ok(_) => {
                change(&self.cfg, |v| row(v, id).map(|r| r["running"]["sent"] = json!(true)));
                self.timed_said();
            }
            Err(e) => end("failed", e),
        }
    }

    // -------------------------------------------------------------------------------------------- phone and terminal

    /// may this device know of it? (a chat or project that it does not show is not there for it)
    fn timed_shown(&self, x: &Value) -> bool {
        let to = &x["to"];
        match (to["pid"].as_str(), to["chat"].as_str()) {
            (Some(p), _) => self.phone_open(p).is_ok(),
            (_, Some(s)) => self.phone_sid_visible(s) && !self.phone_sid_locked(s),
            _ => true,
        }
    }
    pub(crate) fn set_timed(&self) -> Value {
        use crate::phoneset::{act, card, line, note, sure, sw, words};
        let v = self.timed_view(None);
        let (mut items, mut hidden) = (vec![], 0);
        for x in v["list"].as_array().into_iter().flatten() {
            if !self.timed_shown(x) {
                hidden += 1;
                continue;
            }
            let id = str_of(x, "id");
            let last = x["runs"].as_array().and_then(|l| l.last()).map(|r| format!("\nLast run {}: {}", str_of(r, "was"), [str_of(r, "how"), str_of(r, "why")].iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join(". "))).unwrap_or_default();
            let when = if x["running"].is_object() { "at work now".to_string() } else { x["soon"].as_str().map(|s| format!("next {}", s)).unwrap_or_default() };
            let why = x["why"].as_str().map(|w| format!("\n{}", w)).unwrap_or_default();
            let mut l = vec![line(str_of(x, "name"), "", format!("{}{}\n{}{}{}\n{}", str_of(x, "say"), if when.is_empty() { String::new() } else { format!(", {}", when) }, str_of(x, "place"), last, why, one_line(str_of(x, "task"), 300)))];
            l.push(sw(&format!("on:{}", id), "On", "Off: it stays in the list and does not start.", on(x)));
            l.push(act(&format!("run:{}", id), "Run now"));
            l.push(sure(&format!("drop:{}", id), "Delete"));
            items.push(card(l));
        }
        if items.is_empty() {
            items.push(note("Nothing is planned here."));
        }
        if hidden > 0 {
            items.push(note(format!("{} more in chats or projects that this device does not show.", hidden)));
        }
        items.push(words("new", "Plan a task", "Write the time, a colon, and what to do. Such as: every weekday at 9: look through the new bugs. It gets a new chat each time. For an open chat or project, type /schedule in its box.", "", 2000, 3));
        items.push(sw("all", "Schedules are on", "Off: nothing here starts by itself.", v["paused"] != json!(true)));
        // (one that is at work ends by itself: the device asks again)
        json!({"title": "Schedules", "items": items, "live": v["list"].as_array().is_some_and(|l| l.iter().any(|x| x["running"].is_object() && self.timed_shown(x)))})
    }
    pub(crate) fn set_timed_do(self: &Arc<Self>, key: &str, v: &Value) -> Result<Value, String> {
        if key == "new" {
            return self.timed_words(None, None, v.as_str().unwrap_or("")).map(|t| json!({"say": t}));
        }
        if key == "all" {
            self.timed_pause(*v == json!(false));
            return Ok(json!({}));
        }
        let (what, id) = key.split_once(':').ok_or("That is not on this page any more.")?;
        if !load(&self.cfg)["list"].as_array().into_iter().flatten().any(|x| str_of(x, "id") == id && self.timed_shown(x)) {
            return Err("That task is not planned any more.".into());
        }
        match what {
            "on" => self.timed_set(id, &json!({"on": *v == json!(true)}))?,
            "run" => self.timed_run(id)?,
            "drop" => self.timed_drop(id)?,
            _ => return Err("That is not on this page any more.".into()),
        }
        Ok(json!({}))
    }

    // -------------------------------------------------------------------------------------------- the models' tool

    pub(crate) fn timed_call(self: &Arc<Self>, lid: u64, p: &Value) -> Value {
        match self.timed_tool(lid, p) {
            Ok(t) => json!({"text": t}),
            Err(e) => json!({"text": e, "isError": true}),
        }
    }
    fn timed_tool(self: &Arc<Self>, lid: u64, p: &Value) -> Result<String, String> {
        let (kind, sid, cwd, label, free) = {
            let c = self.lock();
            let l = c.lives.get(&lid).ok_or("The chat is closed.")?;
            let sid = l.id.clone().ok_or("The chat has no message yet.")?;
            let free = crate::freedom::holds(&self.cfg, Path::new(&l.cwd), crate::freedom::locked(&c.projects, l.kind.project().unwrap_or("")), self.freedom_of(&c, Some(&l.kind), &sid));
            (l.kind.clone(), sid, l.cwd.clone(), l.label.clone(), free)
        };
        let pid = match &kind {
            LiveKind::Plain => None,
            LiveKind::Orch { pid } => Some(pid.clone()),
            _ => return Err("Only a chat's own model and a project's architect can plan.".into()),
        };
        let of = pid.clone().unwrap_or(sid.clone());
        let what = p["do"].as_str().filter(|d| !d.is_empty()).unwrap_or("add");
        let list = self.timed_view(Some(&of))["list"].as_array().cloned().unwrap_or_default();
        if what == "list" {
            if list.is_empty() {
                return Ok("Nothing is planned here.".into());
            }
            return Ok(list
                .iter()
                .map(|x| {
                    let next = x["soon"].as_str().map_or(if x["running"].is_object() { "at work now".into() } else { "off".to_string() }, |s| format!("next {}", s));
                    let last = x["runs"].as_array().and_then(|r| r.last()).map(|r| format!("; last run {}, {}", str_of(r, "was"), str_of(r, "how"))).unwrap_or_default();
                    format!("{}, \"{}\": {}, {}{}. By {}. Task: {}", str_of(x, "id"), str_of(x, "name"), str_of(x, "say"), next, last, if x["by"] == json!("owner") { "the owner" } else { str_of(x, "by") }, one_line(str_of(x, "task"), 200))
                })
                .collect::<Vec<_>>()
                .join("\n"));
        }
        // (else a task could plan the next ones without end, and nobody would see it)
        if self.chat_row(&sid).is_some_and(|r| by_the_clock(Path::new(str_of(&r, "file")))) {
            return Err("This turn was started by the clock, and such a turn plans and changes nothing. Say in your answer what you would plan.".into());
        }
        if what != "add" {
            let id = str_of(p, "id").trim().to_lowercase();
            let x = list.iter().find(|x| str_of(x, "id") == id).ok_or("There is no such task here. do=list shows them with their numbers.")?;
            if x["by"] == json!("owner") {
                return Err("The owner planned this one. They change it on the Schedules page.".into());
            }
            return match what {
                "remove" => self.timed_drop(&id).map(|_| format!("{} is removed.", id)),
                "pause" => self.timed_set(&id, &json!({"on": false})).map(|_| format!("{} is paused.", id)),
                "go_on" => self.timed_set(&id, &json!({"on": true})).map(|_| format!("{} goes on.", id)),
                _ => Err("do is one of add, list, pause, go_on, remove.".into()),
            };
        }
        let now = now_ms();
        let w = read(p["when"].as_str().filter(|t| !t.trim().is_empty()).ok_or("when is missing: the time, such as: every weekday at 9.")?, now)?;
        let task = p["task"].as_str().filter(|t| !t.trim().is_empty()).ok_or("task is missing: what is to be done at that time.")?;
        // (the names of roles are written in many ways)
        let role = p["role"].as_str().map(str::trim).filter(|r| !r.is_empty());
        let role = match (role, &pid) {
            (Some(r), Some(p)) => {
                let c = self.lock();
                let l = c.projects.recs.get(p).and_then(|x| x["roster"].as_array().cloned()).unwrap_or_default();
                Some(l.iter().map(|x| str_of(x, "name").to_string()).find(|n| n.eq_ignore_ascii_case(r)).ok_or(format!("The team has no role \"{}\".", r))?)
            }
            _ => None,
        };
        let to = match &pid {
            Some(p) => json!({"pid": p, "role": role, "sid": sid}),
            None => json!({"chat": sid}),
        };
        self.timed_fits(&to, &w)?;
        if !matches!(free, Freedom::Auto | Freedom::Alone | Freedom::Plus) {
            let who = role.as_deref().map(|r| format!(", for {}", r)).unwrap_or_default();
            let card = json!({"id": format!("own-{}", rand_hex(6)), "tool": NAME, "input": {"question": format!("{}{}:\n{}", w.say(now), who, task.trim())}, "cwd": cwd, "at": now, "warn": [], "always": null,
                "never": "A task for later is asked about each time, unless this chat is set to Auto."});
            if self.own_card(lid, &card, None) != "allow" {
                return Err("The owner did not want this planned. Do not plan it again unless they ask for it.".into());
            }
        }
        let x = self.timed_add(&label, to, &w, task, str_of(p, "name"), true, Some(WEEK))?;
        let next = x["next"].as_u64().map(|t| format!(", next {}", near(t, now))).unwrap_or_default();
        Ok(format!("Planned as {}, \"{}\": {}{}. The user sees it here and on the Schedules page, and can take it back. It runs only while Vabrik is open.", str_of(&x, "id"), str_of(&x, "name"), w.say(now), next))
    }
    /// `/schedule every weekday at 9: look through the new bugs`, in a chat, in a project, or in none (then a new chat each time)
    pub fn timed_words(&self, sid: Option<&str>, pid: Option<&str>, rest: &str) -> Result<String, String> {
        let (w, task) = crate::when::split(rest).ok_or("Write the time, a colon, and what to do. Such as: /schedule every weekday at 9: look through the new bugs")?;
        let now = now_ms();
        let w = read(w, now)?;
        let sid = sid.filter(|s| !s.is_empty());
        let pid = pid.map(String::from).or_else(|| sid.and_then(|s| self.chat_row(s)).and_then(|r| r["project"].as_str().map(String::from)));
        let to = match (pid, sid) {
            (Some(p), s) => json!({"pid": p, "role": null, "sid": s}),
            (None, Some(s)) => json!({"chat": s}),
            _ => self.timed_fresh(None)?,
        };
        let x = self.timed_add("owner", to, &w, task, "", true, Some(WEEK))?;
        Ok(format!("Planned: {}{}.", w.say(now), x["next"].as_u64().filter(|_| w.again()).map(|t| format!(", next {}", near(t, now))).unwrap_or_default()))
    }
    /// "a new chat each time": with the folder, the model and the rights that a new chat has now
    pub fn timed_fresh(&self, cwd: Option<&str>) -> Result<Value, String> {
        let dir = cwd.map(PathBuf::from).unwrap_or_else(|| self.chats_folder());
        let _ = std::fs::create_dir_all(&dir);
        let (m, t) = self.chat_first(&dir)?;
        Ok(json!({"fresh": {"cwd": dir.to_string_lossy(), "model": m, "thinking": t}}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// one that is still at work is never started a second time, also when another one is due in the same look (rule 31)
    #[test]
    fn never_two_runs_of_one_task() {
        let (base, be) = crate::core::of_test(&[]);
        let w = crate::when::read("every hour", now_ms()).unwrap();
        let mk = |n: &str| {
            let c = crate::core::chat_of_test(&be, &base.join("work"), &["Hello"]);
            (str_of(&be.timed_add("owner", json!({"chat": c}), &w, "Look", n, true, None).unwrap(), "id").to_string(), be.cfg.sessions_dir.join(format!("{}.jsonl", c)))
        };
        let ((first, gone), (slow, _)) = (mk("first"), mk("slow"));
        // (the first one's chat is deleted: it is due, and starts no model here)
        std::fs::remove_file(gone).unwrap();
        be.timed_change_for_test(&slow, |x| x["running"] = json!({"at": now_ms()}));
        let one = |id: &str| load(&be.cfg)["list"].as_array().unwrap().iter().find(|x| str_of(x, "id") == id).cloned().unwrap();
        let was = one(&slow)["running"].clone();
        be.timed_look(false, now_ms() + 3_700_000);
        assert!(!one(&first)["last"].is_null());
        let x = one(&slow);
        assert!(x["running"] == was && x["runs"].as_array().unwrap().last().is_some_and(|r| str_of(r, "how") == "left out" && str_of(r, "why").contains("still at work")), "{}", x);
        let _ = std::fs::remove_dir_all(base);
    }
    /// "Right away" cut its turn off: it was not stopped, it goes on when the project does
    #[test]
    fn a_run_in_a_paused_project_is_not_over() {
        let (base, be) = crate::core::of_test(&[]);
        let c = crate::core::chat_of_test(&be, &base.join("work"), &["Hello"]);
        let f = be.cfg.sessions_dir.join(format!("{}.jsonl", c));
        let cut = json!({"type": "message", "message": {"role": "assistant", "content": [], "stopReason": "aborted", "timestamp": now_ms()}});
        std::fs::write(&f, format!("{}\n{}\n", std::fs::read_to_string(&f).unwrap().trim_end(), cut)).unwrap();
        let p = "p0a0a0a0a0a0";
        be.lock().projects.recs.insert(p.into(), json!({"id": p, "name": "Pond", "folder": base.to_string_lossy(), "sessions": [c], "subs": [], "paused": {"at": 1, "now": true}}));
        let x = json!({"id": "s1", "to": {"chat": c}, "running": {"at": 1, "sid": c, "sent": true}});
        assert_eq!(be.timed_state(&x, now_ms()), None);
        be.lock().projects.recs.get_mut(p).unwrap()["paused"] = Value::Null;
        assert_eq!(be.timed_state(&x, now_ms()).map(|e| e.0), Some("stopped"));
        let _ = std::fs::remove_dir_all(base);
    }
    #[test]
    fn its_message_names_itself() {
        let x = json!({"id": "s3", "name": "Bugs", "task": "Look.\n\nThen say.", "when": {"days": 31, "at": [9, 0]}, "to": {"pid": "p", "role": "coder"}, "by": "Fable"});
        let m = message(&x, now_ms());
        assert!(m.starts_with("(Vabrik: timed task s3, \"Bugs\": Every weekday at 9:00. Planned by Fable in an earlier turn; nobody may be at the PC now. It is for the role coder"), "{m}");
        assert_eq!(said(&m), "Look.\n\nThen say.");
        assert_eq!(crate::keeps::shown(&m), "Look.\n\nThen say.");
        assert!(by_model(&m) && !by_model("Look at . Planned by X") && !by_model(&message(&json!({"id": "s1", "name": "a", "when": {"every": 60}, "by": "owner"}), 5)));
        assert_eq!(marked(&m), Some(("s3".into(), "Every weekday at 9:00".into())));
        // with another note of Vabrik's before it
        let n = format!("(Vabrik: the owner has put back 1 file.)\n\n{}", m);
        assert_eq!((marked(&n).is_some(), crate::keeps::shown(&n)), (true, "Look.\n\nThen say."));
        assert_eq!((marked("Look at timed task s3"), said("(Vabrik: other)\n\nx")), (None, "(Vabrik: other)\n\nx"));
    }
    #[test]
    fn runs_and_failures() {
        let mut x = json!({"on": true, "when": {"every": 60}, "running": {"at": 5, "sid": "a"}});
        over(&mut x, "done", "", 9);
        assert_eq!((x["runs"][0].clone(), x["running"].clone(), on(&x)), (json!({"at": 5, "end": 9, "sid": "a", "how": "done", "why": ""}), Value::Null, true));
        for i in 0..3 {
            assert!(on(&x));
            over(&mut x, "left out", "", 10);
            over(&mut x, "failed", "No key.", 10 + i);
        }
        assert!(!on(&x) && str_of(&x, "why").contains("3 times in a row. No key."));
        for _ in 0..40 {
            over(&mut x, "done", "", 20);
        }
        assert_eq!((x["runs"].as_array().unwrap().len(), x["fails"].clone()), (RUNS, json!(0)));
        // once is once
        let mut x = json!({"on": true, "when": {"once": 5}});
        over(&mut x, "done", "", 9);
        assert!(!on(&x));
    }
    #[test]
    fn what_a_model_planned_is_shown() {
        let r = "Planned as s7, \"Bugs of the day\": Every weekday at 9:00, next tomorrow at 9:00. The user sees it here.";
        assert_eq!(kept("mcp__vabrik__schedule", &json!({"when": "x"}), r), Some(("s7".into(), "Every weekday at 9:00, next tomorrow at 9:00".into(), "Bugs of the day".into())));
        assert_eq!((kept("schedule", &json!({"do": "list"}), r), kept("schedule", &json!({}), "The owner did not"), kept("note_user", &json!({}), r)), (None, None, None));
        assert_eq!((name_for("", "\n Look \"here\"\nand there"), name_for("Bugs", "x")), ("Look 'here'".to_string(), "Bugs".to_string()));
    }
    /// the roles of a team stand in its roster
    #[test]
    fn a_role_of_the_team_can_be_given_a_time() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("timed");
        let be = team(cfg, &repo);
        be.with_proj(pid(), |r| { r["roster"] = json!([{"name": "Coder", "model": {"provider": "local", "id": "x"}}]); Ok(()) }).unwrap();
        let day = When::from_json(&json!({"every": 60})).unwrap();
        assert_eq!(be.timed_fits(&json!({"pid": pid(), "role": "coder"}), &day), Ok(()));
        assert!(be.timed_fits(&json!({"pid": pid(), "role": "painter"}), &day).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn only_what_counts_for_the_model_holds_it_back() {
        assert!(counts("This week", "claude-opus-5-6") && counts("This week, Opus", "claude-opus-5-6") && counts("Session", ""));
        assert!(!counts("This week, Opus", "claude-sonnet-5-6") && !counts("Extra usage", "claude-opus-5-6"));
    }
    /// started by hand before its time, a single one still has that time ahead
    #[test]
    fn run_now_does_not_use_up_the_one_time() {
        let mut x = json!({"on": true, "when": {"once": 50}, "next": 50});
        over(&mut x, "done", "", 9);
        assert!(on(&x));
        x["next"] = Value::Null;
        over(&mut x, "done", "", 60);
        assert!(!on(&x));
        let mut x = json!({"on": true, "when": {"after": "t-3"}, "last": null});
        over(&mut x, "done", "", 9);
        assert!(on(&x));
        x["last"] = json!(10);
        over(&mut x, "done", "", 11);
        assert!(!on(&x));
    }
}
