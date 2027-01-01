// The team tries out what it made before it says "done": a model that built nothing of it opens it and uses it as the owner would, once,
// and says what a person would stumble over. Tests say that the parts do what their makers meant; this is the look at the whole.
//   - When: the architect signs off the last open piece, the work is in the folder, and there is something that can be opened. Once for each
//     message of the owner, twice at "Best"; never at "Quick"
//   - Who: a strong model of another maker where the project may use one (second.rs picks it), else the architect's own with an empty head.
//     It works in a copy that is thrown away (judged.rs), and changes nothing
//   - What it finds comes back in the answer to the signing off. The architect decides about each; the same finds are not looked for again
//   - A refusal, no answer in time or an error: the work is signed off as if nobody had been asked, and nobody else is asked
//   - The owner's switch, for each project. On by itself only where the architect sets up the team (autoteam.rs)
use crate::arch::ToolCtx;
use crate::autoteam::Aim;
use crate::core::Shared;
use crate::notes::{arch_of, mkey};
use crate::projects::{one_line, SubSpec};
use crate::second::{cut, listed, quoted, reader};
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Arc;

/// what the switch does, for the owner
pub const SAY: &str = "On: before a team says that it is done, a model that built nothing of it opens the result and uses it as you would. The architect hears what you would stumble over and has it put right. It takes up to ten minutes, once for each thing you ask for (twice at Best).";
/// how it is called in the chat, on the timeline and in the records
pub const NAME: &str = "first visitor";
/// no more than somebody will really put right
const TRIPS: usize = 5;
/// how long the signing off waits for it (a test makes it short)
pub static WAIT_MS: AtomicU64 = AtomicU64::new(10 * 60 * 1000);

pub fn on(rec: &Value) -> bool {
    rec["tryOut"].as_bool().unwrap_or_else(|| crate::autoteam::on(rec) && Aim::of(rec) != Aim::Quick)
}
/// what of the project can be opened, and how. None: nothing that somebody could use, or nothing we know a way into
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// a page of the folder, by its place in it
    Page(String),
    /// it is started with a command: what says so
    Start(String),
}
pub fn way(dir: &Path, tries: &[String]) -> Option<Way> {
    let there = |f: &str| dir.join(f).is_file();
    let page = |w: &str| {
        let f = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '_').replace('\\', "/");
        let low = f.to_lowercase();
        ((low.ends_with(".html") || low.ends_with(".htm")) && !f.contains("..") && !f.contains(':') && there(&f)).then_some(f)
    };
    // (the page that the steps name, else the usual one, else the only one)
    if let Some(f) = tries.iter().flat_map(|t| t.split_whitespace()).find_map(page) {
        return Some(Way::Page(f));
    }
    // (a page that is only a part of something that must be started first shows nothing by itself)
    let starts = std::fs::read(dir.join("package.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| ["start", "dev"].iter().any(|k| v["scripts"][*k].is_string()));
    if starts {
        return Some(Way::Start("package.json names how it is started".into()));
    }
    if let Some(f) = ["index.html", "public/index.html", "dist/index.html", "docs/index.html", "src/index.html"].into_iter().find(|f| there(f)) {
        return Some(Way::Page(f.into()));
    }
    let names: Vec<String> = std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let html: Vec<&String> = names.iter().filter(|n| n.to_lowercase().ends_with(".html")).collect();
    if let [one] = html[..] {
        return Some(Way::Page(one.clone()));
    }
    let main = names.iter().find(|n| ["main.py", "app.py", "main.mjs", "index.mjs", "main.js", "cli.mjs", "cli.js", "cli.py", "project.godot", "package.blood"].contains(&n.to_lowercase().as_str()));
    main.filter(|_| !tries.is_empty() || names.iter().any(|n| n.to_lowercase().starts_with("readme"))).map(|m| Way::Start(format!("{} is where it begins", m)))
}
fn question(wish: &str, brief: &str, tries: &[String], w: &Way) -> String {
    let mut b = String::from("You are the first person to use what a team just made. You built nothing of it, and nobody explains it to you.\n");
    for (t, x) in [("What the owner asked for", wish), ("What it is meant to be", brief)] {
        if !x.trim().is_empty() {
            b.push_str(&format!("\n{}:\n{}\n", t, quoted(x)));
        }
    }
    if !tries.is_empty() {
        b.push_str(&format!("\nHow the team says one sees that it works:\n{}\n", tries.iter().enumerate().map(|(n, t)| format!("{}. {}", n + 1, t)).collect::<Vec<_>>().join("\n")));
    }
    b.push_str(&match w {
        Way::Page(f) => format!("\nOpen {} with check_page and use it as a person would: go through the steps with `press` (press, type, use keys, wait) and look at the picture after each. Then the same at the width of a phone.\n", f),
        Way::Start(s) => format!("\nThis folder is a copy of your own that is thrown away afterwards. Start it as its README says ({}), and use it as a person would: go through the steps and look at what comes back. End every program that you started.\n", s),
    });
    b.push_str(&format!(
        "Then try two or three things that are on no list: what somebody curious would press, an empty field, the same thing twice.\n\
Change nothing. Read the code only to say where something that you saw comes from. You have about eight minutes.\n\
\nWrite down what a person would stumble over, the worst first, at most {}, each in one or two sentences:\n\
TRIP: what you did, what happened, and what somebody expects there.\n\
Only what you saw yourself. Taste is no fault, unless it goes against what the owner asked for. When nothing is in the way, answer NOTHING IN THE WAY and say in one sentence what you tried. When you could not open it at all, say so and why, without any of these words.",
        TRIPS
    ));
    b
}
/// what a person would stumble over. None: it gave no answer that can be used
pub(crate) fn trips(report: &str) -> Option<Vec<String>> {
    listed(report, "TRIP", "NOTHING IN THE WAY", TRIPS)
}
/// is anything of the work still open, or not in the folder yet?
pub(crate) fn open(rec: &Value) -> bool {
    let of = |k: &str, l: &[&str]| rec[k].as_array().into_iter().flatten().any(|t| l.contains(&str_of(t, "status")) || l.contains(&str_of(t, "state")));
    let l = rec["queue"]["items"].as_array().map(|a| &a[..]).unwrap_or(&[]);
    // (one that was sent back is over once a newer one for its task came after it)
    let waits = |(n, i): (usize, &Value)| match str_of(i, "state") {
        "queued" | "merging" | "testing" | "ready" => true,
        "bounced" => !l[n + 1..].iter().any(|x| x["task"] == i["task"] && x["task"].is_string()),
        _ => false,
    };
    of("board", &["planned", "queued", "running", "review", "blocked"]) || l.iter().enumerate().any(waits)
        || rec["subs"].as_array().into_iter().flatten().any(|s| matches!(str_of(s, "status"), "queued" | "working" | "waiting"))
}

/// somebody who uses it for the first time
#[derive(Clone)]
pub(crate) struct Visitor {
    pub way: Way,
    pub tries: Vec<String>,
    pub model: Value,
    pub effort: String,
    pub label: String,
}

impl Shared {
    /// who uses the thing for the first time, and what of it can be opened. None: nobody could
    pub(crate) fn visitor(&self, rec: &Value) -> Option<Visitor> {
        let tries: Vec<String> = rec["try"].as_array().into_iter().flatten().map(js_string).collect();
        let way = way(Path::new(str_of(rec, "folder")), &tries)?;
        // (a page is looked at with our own tool: it can be switched off, and it needs a browser on this PC)
        if matches!(way, Way::Page(_)) && (crate::policies::file_value(&self.cfg, str_of(rec, "id"), "tools")["check_page"] == json!(false) || !crate::toolbox::page::there()) {
            return None;
        }
        // (what is started with a command needs a copy to run it in, and only git makes one)
        if matches!(way, Way::Start(_)) && !self.git_top(Path::new(str_of(rec, "folder"))) {
            return None;
        }
        let plans = self.plans_of(rec);
        let (model, effort) = reader(rec, &self.team_rows_of(rec), &self.score_records(), &|r| Self::plan_used(&plans, r)).unwrap_or_else(|| {
            let a = arch_of(rec);
            (json!({"provider": a["provider"], "id": a["id"]}), String::new())
        });
        // (nobody pays by use for this, and Devin starts nothing here)
        if matches!(str_of(&model, "provider"), "node" | "devin" | crate::service::PROVIDER) {
            return None;
        }
        let label = self.labels().get(&mkey(&model)).cloned().unwrap_or_else(|| mkey(&model));
        Some(Visitor { way, tries, model, effort, label })
    }
    /// a visit is written down: the card for the owner takes its picture from it (checkin.rs)
    pub(crate) fn visited(self: &Arc<Self>, pid: &str, sid: &str, turn: usize, v: &Visitor, fin: &Value, trips: &Option<Vec<String>>) {
        let file = match &v.way {
            Way::Page(f) => json!(f),
            _ => Value::Null,
        };
        let one = json!({"sid": sid, "at": now_ms(), "turn": turn, "sub": fin["id"], "modelLabel": v.label, "file": file, "trips": trips, "status": fin["status"]});
        let _ = self.with_proj(pid, |r| {
            if !r["plays"].is_array() {
                r["plays"] = json!([]);
            }
            if let Some(a) = r["plays"].as_array_mut() {
                a.push(one);
                let n = a.len();
                a.drain(..n.saturating_sub(40));
            }
            Ok(())
        });
    }
    /// it uses the thing and says what it saw: its whole record. `more`: it also says what it missed (rounds.rs)
    pub(crate) fn visits(self: &Arc<Self>, pid: &str, sid: &str, rec: &Value, v: &Visitor, more: bool, stops: u64) -> Value {
        let words = self.chat_row(sid).map(|r| crate::listen::users_words(Path::new(str_of(&r, "file")))).unwrap_or_default();
        let wish = words.iter().rev().take(3).rev().map(|w| cut(w, 2000)).collect::<Vec<_>>().join("\n\n");
        let role = json!({"name": NAME, "model": v.model, "permission": "read", "job": "uses the finished thing for the first time and says what a person would stumble over", "thinking": v.effort, "maxCopies": 1, "visits": matches!(v.way, Way::Start(_))});
        let mut task = question(&wish, &cut(str_of(rec, "brief"), 4000), &v.tries, &v.way);
        if more {
            task = task.replace(" You have about eight minutes.", "");
            task.push_str(crate::rounds::more());
        }
        let spec = SubSpec { pid: pid.into(), parent: sid.into(), role, task, files: vec![], kind: "ask".into(), call: String::new(), via: None, step: None,
            board: None, done: String::new(), contract: None, sess_dir: None, base: None, from: None, folder: None, fresh: true, stops, passed: vec![], cloud: None, after: None, look: Some(String::new()), of: None,
            stepped: Value::Null, pair: Value::Null };
        let me = self.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(me.run_sub(spec)).ok());
        self.waited(pid, &rx, WAIT_MS.load(SeqCst)).or_else(|| {
            self.stop_named(pid, sid, NAME);
            rx.recv_timeout(std::time::Duration::from_secs(20)).ok()
        }).unwrap_or_default()
    }
    /// the result is tried out before the architect says that it is done. What it reads of it ("": nobody was asked, or nothing came of it)
    pub(crate) fn played(self: &Arc<Self>, ctx: &ToolCtx) -> String {
        let rec = self.lock().projects.recs.get(&ctx.pid).cloned().unwrap_or_default();
        if ctx.disp.is_some() || ctx.sub.is_some() || !on(&rec) || open(&rec) {
            return String::new();
        }
        let turn = self.owner_turn(&ctx.parent);
        let had = rec["plays"].as_array().into_iter().flatten().filter(|x| x["sid"] == json!(ctx.parent) && x["turn"] == json!(turn)).count();
        if had >= if Aim::of(&rec) == Aim::Best { 2 } else { 1 } {
            return String::new();
        }
        let Some(v) = self.visitor(&rec) else { return String::new() };
        let label = v.label.clone();
        let say = |t: String| self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "info", "text": t}));
        say(format!("{} tries out what was made, as you would, before the team says that it is done.", label));
        let stops = self.stops_of(&ctx.parent);
        let fin = self.visits(&ctx.pid, &ctx.parent, &rec, &v, false, stops);
        let l = trips(str_of(&fin, "report")).filter(|_| fin["status"] == json!("done"));
        self.visited(&ctx.pid, &ctx.parent, turn, &v, &fin, &l);
        if self.stops_of(&ctx.parent) != stops || self.quitting.load(SeqCst) {
            return String::new();
        }
        match l {
            Some(l) if !l.is_empty() => {
                say(format!("{} tried it out and stumbled over {}. The architect decides what is put right.", label, if l.len() == 1 { "one thing".into() } else { format!("{} things", l.len()) }));
                format!(
                    "\n\nBefore you tell the owner: {} ({}), which built nothing of this, opened it and used it as they would. It stumbled over:\n{}\n\nThat is what one visitor saw; it can be mistaken. Decide about each: have put right what the owner would mind (a task on the board, then sign off again), and name what you leave when you tell them.",
                    label,
                    str_of(&fin, "id"),
                    l.iter().enumerate().map(|(n, x)| format!("{}. {}", n + 1, x)).collect::<Vec<_>>().join("\n")
                )
            }
            Some(_) => {
                say(format!("{} tried it out, and nothing was in the way.", label));
                format!("\n\n{} ({}), which built nothing of this, opened it and used it as the owner would: nothing was in the way.", label, str_of(&fin, "id"))
            }
            None => {
                let why = match str_of(&fin, "status") {
                    "refused" => "declined to try it out".to_string(),
                    "done" => format!("could not try it out: {}", one_line(str_of(&fin, "report"), 200)),
                    "stopped" | "" => "was not through in time".into(),
                    _ => "could not be asked".into(),
                };
                say(format!("{} {}. The work is signed off without it.", label, why.trim_end_matches('.')));
                format!("\n\nNobody has used the whole of it yet: {} {}. Say so when you tell the owner.", label, why.trim_end_matches('.'))
            }
        }
    }
    /// the owner's switch
    pub fn project_tryout(self: &Arc<Self>, pid: &str, on: bool) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            r["tryOut"] = json!(on);
            Ok(())
        })?;
        self.project_get(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("vabrik-played-{}-{}", name, rand_hex(4)));
        for (f, t) in files {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
        d
    }
    #[test]
    fn what_can_be_opened() {
        let page = |f: &str| Some(Way::Page(f.into()));
        let d = dir("page", &[("index.html", ""), ("pond/night.html", "")]);
        assert_eq!(way(&d, &[]), page("index.html"));
        assert_eq!(way(&d, &["Open `pond/night.html`.".into()]), page("pond/night.html"));
        assert_eq!(way(&d, &["Open ../secret.html and C:/x.html".into()]), page("index.html"), "a step never leads out of the folder");
        let _ = std::fs::remove_dir_all(&d);
        let d = dir("one", &[("diary.html", ""), ("notes.txt", "")]);
        assert_eq!(way(&d, &[]), page("diary.html"));
        let _ = std::fs::remove_dir_all(&d);
        let d = dir("start", &[("index.html", ""), ("package.json", "{\"scripts\": {\"start\": \"node server.mjs\"}}")]);
        assert!(matches!(way(&d, &[]), Some(Way::Start(_))));
        let _ = std::fs::remove_dir_all(&d);
        let d = dir("main", &[("main.py", ""), ("README.md", "")]);
        assert!(matches!(way(&d, &[]), Some(Way::Start(_))));
        let _ = std::fs::remove_dir_all(&d);
        let d = dir("none", &[("lib.rs", ""), ("main.py", ""), ("a.html", ""), ("b.html", "")]);
        assert_eq!(way(&d, &[]), None, "nobody says how it is started, and which of two pages is not clear");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn when_the_work_is_through() {
        assert!(!open(&json!({"board": [{"status": "done"}, {"status": "failed"}], "queue": {"items": [{"state": "applied"}]}, "subs": [{"status": "done"}]})));
        let q = |l: &[(&str, &str)]| open(&json!({"queue": {"items": l.iter().map(|(s, t)| json!({"state": s, "task": t})).collect::<Vec<_>>()}}));
        assert!(q(&[("queued", "t-1")]) && q(&[("merging", "t-1")]) && q(&[("bounced", "t-1")]) && q(&[("bounced", "t-1"), ("applied", "t-2")]));
        assert!(!q(&[("bounced", "t-1"), ("applied", "t-1")]), "it was done again since");
        assert!(open(&json!({"board": [{"status": "planned"}]})) && open(&json!({"queue": {"items": [{"state": "ready"}]}})) && open(&json!({"subs": [{"status": "working"}]})));
    }
    #[test]
    fn what_it_says_and_whose_switch_it_is() {
        assert_eq!(trips("I tried it.\n1. TRIP: Pressed Start twice, two games ran at once.\n\nTRIP: The score is cut off on a phone.").unwrap().len(), 2);
        assert_eq!(trips("NOTHING IN THE WAY. I played two rounds."), Some(vec![]));
        assert_eq!(trips("I could not open it: no browser."), None);
        assert!(on(&json!({"auto": {"on": true, "aim": "good"}})) && !on(&json!({"auto": {"on": true, "aim": "quick"}})) && !on(&json!({})) && on(&json!({"tryOut": true})));
    }
}
