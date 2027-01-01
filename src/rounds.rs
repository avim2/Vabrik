// Rounds of improvement: when the first version of something new stands and there is time left, the team does not say "done". It uses the
// result as its owner would, puts right what is wrong, adds what is missed most, and does so again, until the time is used.
// (Without them a team stopped when its list was done, its plan ruled out in the first
// minute what people missed later, and half of its time went into looking at pieces instead of making more.)
//   - When: the architect signs off the last open piece, the work is in the folder, and it goes there by itself (Auto, Auto+, "Works by itself")
//   - How long: the time that the owner named in their words ("take an hour"), else so many rounds as the project is set to. By itself only
//     where the architect sets up the team of something new; never at "Quick"
//   - What: a task that Vabrik puts on the board. With one maker (autoteam.rs, `shape`) it goes there whole; a team shares it out
//   - Fresh eyes: while a round is made, a first visitor (played.rs) uses the version before it. What it saw goes into the round after, so
//     nobody waits for it
//   - The last round brings nothing new: it only puts right
//   - It ends when the time or the rounds are used, when the plan runs low, when the owner says that it is enough, when somebody
//     declined a task, or when a visitor misses nothing. The owner sees each round begin, in the chat and on the timeline
use crate::arch::ToolCtx;
use crate::autoteam::Aim;
use crate::core::Shared;
use crate::notes::arch_of;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

const MIN: u64 = 60_000;
/// off, a few or many: (its word, its name, what it means for the owner)
pub const MUCH: [(&str, &str, &str); 3] = [
    ("off", "Off", "The team stops when its plan is done."),
    ("few", "A few", "Up to 3 rounds."),
    ("long", "Many", "Up to 8 rounds. Uses much more of your plan."),
];
/// what it is, for the owner
pub const SAY: &str = "For something new, and once for the next thing the team finishes after you choose it here. When the first version stands, the team goes on: it uses the result as you would, puts right what is wrong and adds what is missed most, round after round. Name a time in your message (\"take an hour\") and it uses that time. Works where finished work goes into the folder by itself.";
/// with a time named, the time ends it, not the number
const MOST: u64 = 24;
/// what a round takes before one was measured
const USUAL: u64 = 7 * MIN;
/// less than this is no round any more
const SHORT: u64 = 3 * MIN;
/// so much of a plan's window used, and the rounds end
const LOW: f64 = 90.0;
/// so long a round's sign-off waits for a visitor that is nearly through (a test makes it short)
pub static VISITOR_MS: AtomicU64 = AtomicU64::new(60_000);

/// how many rounds the project is set to: what its owner chose, else what fits how much the team may use
pub fn much(rec: &Value) -> &'static str {
    let own = str_of(rec, "improve");
    if let Some(m) = MUCH.iter().find(|m| m.0 == own) {
        return m.0;
    }
    if !crate::autoteam::on(rec) || rec["rounds"]["new"] != json!(true) {
        return "off";
    }
    match Aim::of(rec) {
        Aim::Quick => "off",
        Aim::Good => "few",
        Aim::Best => "long",
    }
}
fn most(much: &str) -> u64 {
    match much {
        "few" => 3,
        "long" => 8,
        _ => 0,
    }
}
/// may this project have rounds at all? What the architect is told of them hangs on it
pub fn on(rec: &Value) -> bool {
    str_of(rec, "improve") != "off" && (much(rec) != "off" || rec["rounds"]["time"].is_object())
}
/// is a row of rounds going on?
fn stands(rec: &Value) -> bool {
    rec["rounds"]["n"].is_u64() && rec["rounds"]["over"].is_null()
}
/// are rounds going on in this chat?
pub(crate) fn goes(rec: &Value, sid: &str) -> bool {
    stands(rec) && rec["rounds"]["sid"] == json!(sid)
}
/// the time that the owner named, as long as no row of rounds has used it: when they named it, and how many minutes
fn named(rec: &Value) -> Option<(u64, u64)> {
    let s = &rec["rounds"];
    let (at, min) = (s["time"]["at"].as_u64()?, s["time"]["min"].as_u64()?);
    (at > s["used"].as_u64().unwrap_or(0)).then_some((at, min))
}
/// may a row of rounds begin? Once for something new, once more when the owner chose them anew, and whenever they name a time
fn begins(rec: &Value) -> bool {
    on(rec) && (named(rec).is_some() || much(rec) != "off" && (!rec["rounds"]["n"].is_u64() || rec["rounds"]["again"] == json!(true)))
}
/// is something of this chat still open or at work? A first visitor is no work
fn busy(rec: &Value, sid: &str) -> bool {
    let l = |k: &str| rec[k].as_array().into_iter().flatten();
    let mine = |x: &Value| matches!(str_of(x, "sid"), "") || str_of(x, "sid") == sid;
    l("board").any(|t| mine(t) && matches!(str_of(t, "status"), "planned" | "queued" | "running" | "review" | "blocked"))
        || l("subs").any(|s| str_of(s, "parent") == sid && str_of(s, "role") != crate::played::NAME && matches!(str_of(s, "status"), "queued" | "working" | "waiting"))
        || queued(rec, sid, &["testing", "bounced"])
}
/// has the merge queue finished work of this chat in one of these states?
fn queued(rec: &Value, sid: &str, states: &[&str]) -> bool {
    let of = |i: &Value| rec["subs"].as_array().into_iter().flatten().any(|s| s["id"] == i["sub"] && str_of(s, "parent") == sid);
    rec["queue"]["items"].as_array().into_iter().flatten().any(|i| states.contains(&str_of(i, "state")) && of(i))
}
/// the visitors that are at work right now, by project
static LOOKS: Mutex<Vec<String>> = Mutex::new(vec![]);
fn looks(pid: &str) -> bool {
    LOOKS.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|p| p == pid)
}
/// the one maker of the project, where it has one
pub fn maker(rec: &Value) -> Option<&str> {
    if rec["auto"]["shape"] != json!("one") {
        return None;
    }
    let l: Vec<&str> = rec["roster"].as_array()?.iter().filter(|r| matches!(str_of(r, "permission"), "write" | "run")).map(|r| str_of(r, "name")).collect();
    if let [one] = l[..] { Some(one) } else { None }
}

/// the spans of time that somebody's words name, in minutes: "an hour", "half an hour", "90 min", "2h", "an hour and a half"
pub fn spans(words: &str) -> Vec<u64> {
    let mut w: Vec<String> = vec![];
    // ("1,5 hours")
    let c: Vec<char> = words.chars().collect();
    let digit = |i: Option<usize>| i.and_then(|i| c.get(i)).is_some_and(char::is_ascii_digit);
    let words: String = c.iter().enumerate().map(|(i, x)| if *x == ',' && digit(i.checked_sub(1)) && digit(Some(i + 1)) { '.' } else { *x }).collect();
    for t in words.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '.')) {
        let t = t.trim_matches('.');
        // ("30min": the number and its unit are two words)
        let n = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
        w.extend([&t[..n], &t[n..]].into_iter().filter(|x| !x.is_empty()).map(String::from));
    }
    let number = |t: &str| -> Option<f64> {
        const L: [(&str, f64); 19] = [("a", 1.0), ("an", 1.0), ("one", 1.0), ("two", 2.0), ("three", 3.0), ("four", 4.0), ("five", 5.0), ("six", 6.0), ("seven", 7.0), ("eight", 8.0), ("nine", 9.0), ("ten", 10.0), ("twelve", 12.0), ("fifteen", 15.0), ("twenty", 20.0), ("thirty", 30.0), ("forty", 40.0), ("sixty", 60.0), ("ninety", 90.0)];
        L.iter().find(|x| x.0 == t).map(|x| x.1).or_else(|| t.parse::<f64>().ok().filter(|n| *n > 0.0 && *n < 1000.0))
    };
    let unit = |t: &str| match t {
        "hour" | "hours" | "hr" | "hrs" | "h" => Some(60.0),
        "minute" | "minutes" | "min" | "mins" => Some(1.0),
        _ => None,
    };
    let mut out: Vec<u64> = vec![];
    // (where the span before ended: "1 hour 30 minutes" is one)
    let mut before: Option<(usize, f64)> = None;
    for i in 0..w.len() {
        let Some(u) = unit(&w[i]) else { continue };
        let at = |k: usize| i.checked_sub(k).and_then(|j| w.get(j)).map(String::as_str).unwrap_or("");
        let mut m = if at(1) == "half" && matches!(at(2), "a" | "an") && at(3) == "and" && number(at(4)).is_some() {
            (number(at(4)).unwrap_or(0.0) + 0.5) * u
        } else if matches!(at(1), "a" | "an") && at(2) == "of" && matches!(at(3), "quarter" | "quarters") {
            0.25 * u * number(at(4)).unwrap_or(1.0)
        } else if matches!(at(1), "a" | "an") && at(2) == "half" || at(1) == "half" {
            0.5 * u
        } else if at(1) == "of" && at(2) == "couple" {
            2.0 * u
        } else if let Some(n) = number(at(1)) {
            n * u
        } else {
            continue;
        };
        let next = |k: usize| w.get(i + k).map(String::as_str).unwrap_or("");
        if u == 60.0 && next(1) == "and" && (next(2) == "half" || matches!(next(2), "a" | "an") && next(3) == "half") {
            m += 30.0;
        }
        if let Some((_, b)) = before.filter(|b| u == 1.0 && i - b.0 <= 3) {
            out.push((b + m) as u64);
        }
        before = Some((i, m)).filter(|_| u == 60.0);
        out.push(m as u64);
    }
    out.retain(|m| (5..=720).contains(m));
    out.sort();
    out.dedup();
    out
}
/// what the architect read as the time for the whole work is taken only when the owner's own words name it: when they did, the last time
pub fn given(typed: &[(u64, String)], minutes: u64) -> Option<u64> {
    typed.iter().rev().find(|t| minutes > 0 && spans(&t.1).contains(&minutes)).map(|t| t.0)
}

/// what a round is asked for. `last`: nothing new any more. `room`: the minutes for it. `may_end`: the maker may say that it is good
fn task(last: bool, notes: &str, room: Option<u64>, may_end: bool) -> String {
    let mut s = String::from("Use it again as the person it is for would, from the beginning: at the size of a PC, and at that of a phone where it can be used there. Look closely at what you see, not only at whether it works: at the very first picture, at how the main thing feels when it is done five times, and at how soon it gives something back. What has no picture (a library, a script, numbers, a text) you use through what it gives out: call it, run it, read it as somebody who depends on it.\n");
    s.push_str(if last {
        "This is the last round, so bring in nothing new. Put right what is wrong, what is hard to read or to understand, and what does not fit together, the worst first. Then go through the whole of it once more, also with what somebody had saved before, and leave it whole.\n"
    } else {
        "Then make it better. First whatever is wrong. Then what its owner would love most and does not have yet. For something to play with or to look at: something to find out, a goal, a surprise, more life in it, a better look, a reason to come back tomorrow. For something to work with, being right comes before being new: try it with what people really have (a lot of it, none of it, a wrong line in the middle, a name with an accent) and check its results by hand; then a step less, what they would look for and not find, a clear word when something goes wrong. What the brief names for later is a good place to look; what the owner ruled out stays out.\n\
At the end of this round somebody who opens something to play with or to look at must notice at least two new things; somebody who works with it must get done sooner, or be able to trust it where they could not before. A tool, a library or a report gets nothing that nobody would ask for. Keep what is good, and keep what people have saved. Do not explain or tidy what nobody sees.\n"
    });
    if !notes.is_empty() {
        s.push_str(&format!("\n{}\n", notes));
    }
    if let Some(m) = room {
        s.push_str(&format!("\nYou have about {} minutes for it. Better two things that are finished than five that are begun.\n", m));
    }
    if may_end {
        s.push_str(&format!("\nIf nothing is wrong, and nothing that you could add would be worth it to the person who uses it, change nothing and write {} on a line of its own. Then it is finished.\n", GOOD));
    }
    s.push_str("\nReport in a few lines: what was wrong and is right now, what is new for the person who uses it, and what you would do next.");
    s
}
/// how a maker says that it is good as it is
const GOOD: &str = "NOTHING MORE";
fn good(report: &str) -> bool {
    report.lines().any(|l| l.trim_matches(|c: char| !c.is_alphanumeric()).eq_ignore_ascii_case(GOOD))
}
/// what the visitor of the version before saw, as the next round reads it
fn notes(n: &Value) -> String {
    let l = |k: &str| -> Vec<&str> { n[k].as_array().into_iter().flatten().filter_map(Value::as_str).collect() };
    let (trips, wants) = (l("trips"), l("wants"));
    if trips.is_empty() && wants.is_empty() {
        return String::new();
    }
    let mut s = String::from("Somebody who built nothing of it has used the version before your last changes. Skip what is better by now; they can be mistaken.\n");
    for (t, x) in [("In their way:", trips), ("What they missed:", wants)] {
        if !x.is_empty() {
            s.push_str(&format!("{}\n{}\n", t, x.iter().map(|x| format!("- {}", x)).collect::<Vec<_>>().join("\n")));
        }
    }
    s.trim_end().to_string()
}
/// what the visitor of a round is asked besides what is in the way
pub fn more() -> &'static str {
    "\n\nYou have about four minutes in all, because somebody builds on it meanwhile. After what is in the way, write what would make you stay longer and come back tomorrow, at most four things, the best first, each small enough that one person builds it in ten minutes. Three questions come before all others, and where the answer is no, that is your first WANT:\n\
- The very first picture, before you touch anything: does it give at once the feeling that the wish asks for? (Too pale, too dark, too empty, too small all count.)\n\
- The main thing, done five times in a row: does it stay good, does it differ from time to time, and can it also go wrong?\n\
- What one gets for it: does something come back within the first two minutes, and can it be seen afterwards?\n\
Write them like this:\n\
WANT: what it is, and what one sees or does.\n\
Something to find out, a goal, a surprise, life around it, a better look, a step less: not simply more of the same, and nothing that the owner ruled out. When you miss nothing, leave it out."
}
/// a visitor's report in two parts: what was in the way, and what it missed
pub fn parts(report: &str) -> (&str, &str) {
    let mut at = 0;
    for l in report.split_inclusive('\n') {
        let t = l.trim_start_matches(|c: char| c.is_whitespace() || c.is_ascii_digit() || "*-#.)•>".contains(c)).to_uppercase();
        if t.starts_with("WANT") && t[4..].trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '*').starts_with(':') {
            return report.split_at(at);
        }
        at += l.len();
    }
    (report, "")
}
/// how long the rounds took so far, on average: each from its beginning to the next one's
fn usual(list: &Value, now: u64) -> u64 {
    let at: Vec<u64> = list.as_array().into_iter().flatten().filter_map(|r| r["at"].as_u64()).chain(std::iter::once(now)).collect();
    let took: Vec<u64> = at.windows(2).map(|w| w[1].saturating_sub(w[0])).collect();
    if took.is_empty() { USUAL } else { took.iter().sum::<u64>() / took.len() as u64 }
}
/// the time of day on this PC: "11:32"
pub fn clock(ms: u64) -> String {
    let t = local_time(ms);
    format!("{}:{:02}", t.hour, t.minute)
}
/// is this folder new: nothing in it yet but what belongs to Git, notes for models and a first README?
pub fn empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|l| l.flatten().all(|e| {
        let n = e.file_name().to_string_lossy().to_lowercase();
        n.starts_with('.') || matches!(n.as_str(), "readme.md" | "agents.md" | "claude.md" | "gemini.md")
    }))
}
fn mins(ms: u64) -> String {
    let m = (ms + MIN / 2) / MIN;
    if m == 1 { "1 minute".into() } else { format!("{} minutes", m) }
}

/// where the rounds of a project are, for its pages. None: none go on
pub fn state(rec: &Value) -> Option<String> {
    let s = &rec["rounds"];
    let n = s["n"].as_u64().filter(|n| *n > 1 && s["over"].is_null())?;
    let of = match s["until"].as_u64() {
        Some(u) => format!("until {}", clock(u)),
        None => format!("of {}", s["most"].as_u64().unwrap_or(0) + 1),
    };
    Some(format!("Round {} {} is at work{}", n, of, if s["stop"] == json!(true) { ", and it is the last one." } else { "." }))
}

/// what comes next, by the numbers alone
#[derive(Debug, PartialEq)]
pub enum Next {
    /// another round, and whether it is the last one
    Go(bool),
    Over(&'static str),
}
/// `done`: rounds of improvement so far. `left`: what is left of the time the owner gave
pub fn next(done: u64, most: u64, left: Option<u64>, usual: u64, used: Option<f64>) -> Next {
    if used.is_some_and(|u| u >= LOW) {
        return Next::Over("the plan is nearly used up");
    }
    match left {
        Some(l) if l < SHORT.max(usual / 2) => Next::Over("the time is used"),
        _ if done >= most => Next::Over("those were all rounds"),
        // (what is left after the last one is no round any more)
        Some(l) => Next::Go(l < usual + SHORT.max(usual / 2) || done + 1 == most),
        None => Next::Go(done + 1 == most),
    }
}

impl Shared {
    /// the owner's choice for a project
    pub fn project_improve(self: &Arc<Self>, pid: &str, much: &str) -> Result<Value, String> {
        let m = MUCH.iter().find(|m| m.0 == much).ok_or("That is not one of the choices.")?;
        self.with_proj(pid, |r| {
            r["improve"] = json!(m.0);
            // (chosen anew, it holds for the next thing that is finished)
            r["rounds"]["again"] = json!(m.0 != "off");
            Ok(())
        })?;
        if m.0 == "off" {
            let _ = self.project_enough(pid);
        }
        self.write_roster_file(pid);
        self.project_get(pid)
    }
    /// the owner says that it is good now: what is at work comes to its end, and no other round begins
    pub fn project_enough(self: &Arc<Self>, pid: &str) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            if !stands(r) {
                return Err("No rounds are going on in this project.".into());
            }
            r["rounds"]["stop"] = json!(true);
            let sid = str_of(&r["rounds"], "sid").to_string();
            if !busy(r, &sid) {
                (r["rounds"]["over"], r["rounds"]["ended"]) = (json!(ENOUGH), json!(now_ms()));
            }
            Ok(())
        })?;
        self.push_sessions();
        self.project_get(pid)
    }
    /// the rounds that this chat has going end here: it was stopped or deleted
    pub(crate) fn rounds_end(&self, sid: &str, why: &str) {
        let l: Vec<String> = self.lock().projects.recs.iter().filter(|(_, r)| goes(r, sid)).map(|(p, _)| p.clone()).collect();
        for pid in l {
            let _ = self.with_proj(&pid, |r| {
                if goes(r, sid) {
                    (r["rounds"]["over"], r["rounds"]["ended"]) = (json!(why), json!(now_ms()));
                }
                Ok(())
            });
        }
    }
    /// does finished work go into this project's folder by itself, in the mode of this chat?
    fn rounds_may(&self, pid: &str, rec: &Value, sid: &str) -> bool {
        match crate::mqueue::way(rec) {
            crate::mqueue::Way::Click => false,
            crate::mqueue::Way::Itself | crate::mqueue::Way::AsChat => self.free_here(pid, sid) >= crate::freedom::Freedom::Auto,
        }
    }
    /// may rounds begin in this chat, or do they go on? What the architect reads about it with its team
    pub(crate) fn rounds_say(&self, ctx: &ToolCtx) -> &'static str {
        let rec = self.lock().projects.recs.get(&ctx.pid).cloned().unwrap_or_default();
        if (goes(&rec, &ctx.parent) || begins(&rec)) && self.rounds_may(&ctx.pid, &rec, &ctx.parent) { IN_ROUNDS } else { "" }
    }
    /// The last open piece was signed off (`done`: what this sign-off closed): what the architect reads instead of "done".
    /// None: this project has no rounds, or not now
    pub(crate) fn rounds_next(self: &Arc<Self>, ctx: &ToolCtx, p: &Value, done: &[String]) -> Option<String> {
        if ctx.disp.is_some() || ctx.sub.is_some() {
            return None;
        }
        let sid = ctx.parent.as_str();
        let get = || self.lock().projects.recs.get(&ctx.pid).cloned().unwrap_or_default();
        let rec = get();
        let going = goes(&rec, sid);
        let enough = p["enough"] == json!(true) || p["enough"] == json!("true");
        if enough {
            // (it holds also while a piece is still open)
            let _ = self.with_proj(&ctx.pid, |r| {
                if goes(r, sid) {
                    r["rounds"]["stop"] = json!(true);
                } else if !stands(r) {
                    (r["rounds"]["used"], r["rounds"]["again"]) = (json!(now_ms()), Value::Null);
                    if !r["rounds"]["n"].is_u64() {
                        (r["rounds"]["n"], r["rounds"]["over"]) = (json!(1), json!(ENOUGH));
                    }
                }
                Ok(())
            });
        }
        // (a row in another chat of the project is left alone)
        if !going && (enough || stands(&rec) || !begins(&rec)) {
            return None;
        }
        if !self.rounds_may(&ctx.pid, &rec, sid) {
            self.rounds_end(sid, "finished work waits for you in this chat");
            return None;
        }
        let stops = self.stops_of(sid);
        let halted = || self.stops_of(sid) != stops || self.quitting.load(SeqCst);
        self.mq_settled(&ctx.pid, &halted);
        // (a project made out of one wish: what was signed off just now goes in and is committed)
        self.here_settled(&ctx.pid, &halted);
        let rec = get();
        if halted() || crate::pause::is(&rec) {
            return None;
        }
        if going && done.is_empty() && !enough {
            return Some(format!("\n\nRound {} is still to be done: nothing of it was signed off here. Hand it out if nobody is at it.", rec["rounds"]["n"]));
        }
        if busy(&rec, sid) {
            return enough.then(|| "\n\nNo other round begins after what is still open.".into());
        }
        if queued(&rec, sid, &["ready"]) {
            self.rounds_end(sid, "some of the work waits for your Apply");
            return None;
        }
        // a visitor that is nearly through is waited for, and nobody looks at an old version any longer
        let end = now_ms() + VISITOR_MS.load(SeqCst);
        while going && looks(&ctx.pid) && now_ms() < end && !halted() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if looks(&ctx.pid) {
            self.stop_named(&ctx.pid, sid, crate::played::NAME);
            let end = now_ms() + 20_000;
            while looks(&ctx.pid) && now_ms() < end {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        let rec = get();
        if halted() || crate::pause::is(&rec) || goes(&rec, sid) != going {
            return None;
        }
        // ---- what is left
        let now = now_ms();
        let s = &rec["rounds"];
        let time = named(&rec);
        let n = if going { s["n"].as_u64().unwrap_or(1) + 1 } else { 2 };
        let began = if going { s["began"].as_u64().unwrap_or(now) } else { now };
        // (a time that the owner named meanwhile counts from then on)
        let until = time.map(|t| t.0 + t.1 * MIN).or(s["until"].as_u64().filter(|_| going));
        let tries: Vec<String> = rec["try"].as_array().into_iter().flatten().map(js_string).collect();
        let most = match (until, going) {
            (Some(_), _) => MOST,
            (None, true) => s["most"].as_u64().unwrap_or(0),
            // (what nobody can open, a script say, is looked at once more, and that is it)
            _ => most(much(&rec)).min(if crate::played::way(Path::new(str_of(&rec, "folder")), &tries).is_some() { MOST } else { 1 }),
        };
        let list = if going { s["list"].clone() } else { json!([]) };
        let usual = usual(&list, now);
        let seen = if going { s["notes"].clone() } else { Value::Null };
        let plans = self.plans_of(&rec);
        let used = std::iter::once(arch_of(&rec).clone()).chain(rec["roster"].as_array().into_iter().flatten().map(|r| r["model"].clone())).filter_map(|m| Self::plan_used(&plans, &m)).reduce(f64::max);
        let subs = || rec["subs"].as_array().into_iter().flatten().filter(|x| str_of(x, "parent") == sid);
        // (declined work is nobody else's: not in a round either, whoever would do it)
        let since = if going { began.min(s["since"].as_u64().unwrap_or(began)) } else { time.map(|t| t.0).or(rec["auto"]["began"].as_u64()).unwrap_or(0) };
        let declined = subs().any(|x| x["status"] == json!("refused") && x["created"].as_u64().unwrap_or(0) >= since);
        let task_of = list.as_array().and_then(|a| a.last()).map(|r| r["task"].clone()).filter(Value::is_string);
        let is_good = until.is_none() && task_of.is_some_and(|t| subs().any(|x| x["board"] == t && good(str_of(x, "report"))));
        let bored = until.is_none() && seen["trips"].as_array().is_some_and(|a| a.is_empty()) && seen["wants"].as_array().is_some_and(|a| a.is_empty());
        let next = if enough || going && s["stop"] == json!(true) {
            Next::Over(ENOUGH)
        } else if declined {
            Next::Over("somebody declined a task")
        } else if is_good {
            Next::Over("its maker finds nothing more that is worth it")
        } else if bored {
            Next::Over("a first visitor missed nothing")
        } else if time.is_none() && list.as_array().and_then(|a| a.last()).is_some_and(|r| r["last"] == json!(true)) {
            // (it was called the last one: the few minutes behind it are nobody's)
            Next::Over(if until.is_some() { "the time is used" } else { "those were all rounds" })
        } else {
            next(n - 2, most, until.map(|u| u.saturating_sub(now)), usual, used)
        };
        // (two sign-offs in one breath: only one of them goes on)
        let (was, over) = (s["n"].clone(), s["over"].clone());
        let same = |r: &Value| r["rounds"]["n"] == was && r["rounds"]["over"] == over;
        let last = match next {
            Next::Go(last) => last,
            Next::Over(why) => {
                let done = n - 2;
                let put = self.with_proj(&ctx.pid, |r| {
                    if !same(r) {
                        return Err(String::new());
                    }
                    let s = &mut r["rounds"];
                    if !going {
                        (s["n"], s["began"], s["sid"]) = (json!(1), json!(began), json!(sid));
                    }
                    (s["over"], s["ended"], s["used"], s["again"]) = (json!(why), json!(now), json!(now), Value::Null);
                    Ok(())
                });
                if put.is_err() {
                    return Some(String::new());
                }
                if done == 0 {
                    return None;
                }
                self.emit(json!({"t": "notice", "sid": sid, "level": "info", "text": format!("The rounds are over after {}: {}.", if done == 1 { "one".to_string() } else { done.to_string() }, why)}));
                self.push_sessions();
                let open = notes(&seen);
                return Some(format!(
                    "\n\nThe rounds are over ({}). Now tell the owner that it is ready: what it is and how to open it, then in one line for each round what it brought.{}",
                    why,
                    if open.is_empty() { String::new() } else { format!(" The last visitor saw the version before the last one. Name what is still so, in a sentence:\n{}", open) }
                ));
            }
        };
        // ---- the round
        let left = until.map(|u| u.saturating_sub(now));
        let room = left.map(|l| (l.saturating_sub(MIN) / MIN).clamp(3, 9));
        let brief = task(last, &notes(&seen), room, until.is_none() && !last);
        let one = maker(&rec).map(String::from);
        let title = if last { format!("Round {}: put right what is left", n) } else { format!("Round {}: make it better", n) };
        let made = self.with_proj(&ctx.pid, |r| {
            if !same(r) {
                return Err(String::new());
            }
            let id = one.as_ref().map(|m| {
                let id = crate::board::new_task(r, &title, "code", "vabrik", sid);
                if let Some(t) = crate::board::task_mut(r, &id) {
                    (t["brief"], t["role"]) = (json!(brief), json!(m));
                    t["done"] = json!(if last { "Nothing that was found is left in the way" } else { "Two things that somebody who opens it notices are new, and nothing that worked is broken" });
                }
                id
            });
            let s = &mut r["rounds"];
            if !going {
                (s["sid"], s["began"], s["since"], s["list"]) = (json!(sid), json!(began), json!(since), json!([]));
                (s["over"], s["stop"], s["again"]) = (Value::Null, Value::Null, Value::Null);
            }
            if let Some(t) = time {
                s["used"] = json!(t.0);
            }
            (s["n"], s["until"], s["most"], s["notes"], s["looks"]) = (json!(n), json!(until), json!(most), Value::Null, Value::Null);
            if let Some(a) = s["list"].as_array_mut() {
                a.push(json!({"n": n, "at": now, "last": last, "task": id}));
            }
            Ok(id)
        });
        let Ok(id) = made else { return Some(String::new()) };
        let time = left.map(|l| format!("{} left, until {}", mins(l), clock(until.unwrap_or(0))));
        self.emit(json!({"t": "notice", "sid": sid, "level": "info", "text": format!("Round {}{}{}: {}.", n, if until.is_none() { format!(" of {}", most + 1) } else { String::new() }, time.as_ref().map(|t| format!(" ({})", t)).unwrap_or_default(), if last { "the last one, only to put right what is left" } else { "it is used as you would, and made better" })}));
        self.tl(&ctx.pid, crate::timeline::mark(&self.tl_ctx_stub(ctx), "round", &title, json!({"n": n, "last": last, "until": until})));
        self.push_sessions();
        // (nobody looks at what the last round would not hear of any more)
        if !last && left.is_none_or(|l| l > 2 * usual) {
            self.rounds_visit(ctx, n - 1, stops);
        }
        let who = match (&one, &id) {
            (Some(m), Some(id)) => format!("It stands on the board as {}. Hand it to {} at once: delegate with its board_id, and as the task only \"Round {}\" with what you want to add to it, if anything. Do not plan or look yourself first: that is what the round is for.", id, m, n),
            _ => format!("Share it out: the pieces that are worth most, as many as can be made side by side without touching the same files, each as a task on the board, all handed out in one message. Big plans are for the time after. This is what the round is for:\n\n{}", brief),
        };
        Some(format!(
            "\n\nIt is not finished yet, so do not tell the owner that it is: this is round {}{}. {}\nWhen it is back and in order, sign it off. Vabrik then says whether another round follows. If the owner says that it is good as it is, sign off with enough: true.",
            n,
            time.map(|t| format!(", {}", t)).unwrap_or_default(),
            who
        ))
    }
    /// somebody who built nothing of it uses the version that stands now, while the next round is made
    fn rounds_visit(self: &Arc<Self>, ctx: &ToolCtx, of: u64, stops: u64) {
        let rec = self.lock().projects.recs.get(&ctx.pid).cloned().unwrap_or_default();
        // (the owner's own switch; and without Git there is no still copy to look at, only the files that are being changed)
        if rec["tryOut"] == json!(false) || !self.git_top(Path::new(str_of(&rec, "folder"))) {
            return;
        }
        let Some(v) = self.visitor(&rec) else { return };
        {
            let mut l = LOOKS.lock().unwrap_or_else(|e| e.into_inner());
            if l.contains(&ctx.pid) {
                return;
            }
            l.push(ctx.pid.clone());
        }
        let _ = self.with_proj(&ctx.pid, |r| {
            r["rounds"]["looks"] = json!(of);
            Ok(())
        });
        let (me, pid, sid) = (self.clone(), ctx.pid.clone(), ctx.parent.clone());
        std::thread::spawn(move || {
            let fin = me.visits(&pid, &sid, &rec, &v, true, stops);
            let (way, wants) = parts(str_of(&fin, "report"));
            let done = fin["status"] == json!("done");
            let trips = crate::played::trips(way).filter(|_| done);
            let wants = crate::second::listed(wants, "WANT", "", 4).filter(|_| done).unwrap_or_default();
            me.visited(&pid, &sid, me.owner_turn(&sid), &v, &fin, &trips);
            let _ = me.with_proj(&pid, |r| {
                let s = &mut r["rounds"];
                if s["looks"] == json!(of) {
                    s["looks"] = Value::Null;
                    // (what it could not open or did not answer is no word about the thing)
                    s["notes"] = if trips.is_none() && wants.is_empty() { Value::Null } else { json!({"of": of, "label": v.label, "trips": trips.clone().unwrap_or_default(), "wants": wants, "sub": fin["id"]}) };
                }
                Ok(())
            });
            LOOKS.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| *p != pid);
        });
    }
    /// The architect named the time that the owner gave for the whole work (team_plan, `minutes`): when they named it. Err: what it reads
    /// instead
    pub(crate) fn rounds_time(&self, ctx: &ToolCtx, minutes: u64) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(&ctx.pid).cloned().unwrap_or_default();
        let file = self.chat_row(&ctx.parent).map(|r| std::path::PathBuf::from(str_of(&r, "file"))).unwrap_or_default();
        let Some(at) = given(&crate::listen::users_said(&file), minutes) else {
            return Err("The owner's words name no such time for the work, so the rounds go by the project's own setting.".into());
        };
        if str_of(&rec, "improve") == "off" || !self.rounds_may(&ctx.pid, &rec, &ctx.parent) {
            return Err(format!("The owner's {} minutes are a limit for the work, not rounds: {}.", minutes, if str_of(&rec, "improve") == "off" { "they have switched those off" } else { "in this chat finished work waits for them" }));
        }
        if at <= rec["rounds"]["used"].as_u64().unwrap_or(0) {
            return Err("That time was used already. A new one counts when the owner names it anew.".into());
        }
        Ok(json!({"min": minutes, "at": at}))
    }
}
const ENOUGH: &str = "you said that it is enough";
const IN_ROUNDS: &str = "\nThis goes in rounds. The first version is small but whole, and stands after about a quarter of the time. Its first picture already has the feeling that the wish asks for, and the main thing in it is good to do. When you sign off the last piece of it, Vabrik starts the next round and tells you what to hand out, and so on until the time or the rounds are used. So nothing good has to be left out for good: it comes later.";
/// what the architect reads about it, with its team
pub fn told(rec: &Value) -> &'static str {
    if str_of(rec, "improve") == "off" { "" } else { "- When the owner's words name a time for the whole work (\"in an hour\"), give it to team_plan as `minutes`. Its answer says whether the work goes in rounds.\n" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_read_from_the_owners_own_words() {
        for (t, want) in [
            ("Make a quick little game, whatever could be reasonably done in an hour and looks cozy", vec![60]),
            ("you have half an hour", vec![30]),
            ("take 2h", vec![120]),
            ("take 1.5 hours for it", vec![90]),
            ("an hour and a half should do", vec![90]),
            ("1 hour 30 minutes, no more", vec![30, 60, 90]),
            ("in 45min please", vec![45]),
            ("a couple of hours", vec![120]),
            ("one and a half hours", vec![90]),
            ("a quarter of an hour", vec![15]),
            ("three quarters of an hour", vec![45]),
            ("1,5 hours at most", vec![90]),
            ("make me a game", vec![]),
            ("a clock with three hands", vec![]),
            ("wait a minute", vec![]),
            ("it ran for 5000 hours", vec![]),
        ] {
            assert_eq!(spans(t), want, "{}", t);
        }
        let l = [(5, "Whatever can be done in an hour".to_string()), (7, "Hi".to_string())];
        assert_eq!([given(&l, 60), given(&l, 90), given(&l, 0)], [Some(5), None, None]);
    }
    #[test]
    fn rounds_go_on_while_there_is_time_and_the_last_one_is_known() {
        let m = |n: u64| Some(n * MIN);
        assert_eq!(next(0, MOST, m(50), 7 * MIN, None), Next::Go(false));
        assert_eq!(next(5, MOST, m(9), 7 * MIN, None), Next::Go(true), "no other one fits behind it");
        assert_eq!(next(6, MOST, m(3), 7 * MIN, None), Next::Over("the time is used"));
        assert_eq!(next(6, MOST, m(0), 7 * MIN, None), Next::Over("the time is used"));
        assert_eq!([next(0, 3, None, USUAL, None), next(2, 3, None, USUAL, None)], [Next::Go(false), Next::Go(true)]);
        assert_eq!(next(3, 3, None, USUAL, None), Next::Over("those were all rounds"));
        assert_eq!(next(0, 0, None, USUAL, None), Next::Over("those were all rounds"));
        assert_eq!(next(1, 8, m(40), USUAL, Some(93.0)), Next::Over("the plan is nearly used up"));
        assert_eq!(usual(&json!([{"at": 0}, {"at": 6 * MIN}]), 16 * MIN), 8 * MIN);
        assert_eq!(usual(&json!([]), 5), USUAL);
    }
    #[test]
    fn who_has_rounds() {
        let auto = |aim: &str, new: bool| json!({"auto": {"on": true, "aim": aim}, "rounds": {"new": new}});
        assert_eq!(["quick", "good", "best"].map(|a| much(&auto(a, true))), ["off", "few", "long"]);
        assert_eq!(much(&auto("best", false)), "off", "work in a folder that had something in it before is not new");
        assert_eq!(much(&json!({"improve": "long"})), "long", "the owner's own choice holds everywhere");
        let mut r = auto("good", true);
        r["improve"] = json!("off");
        r["rounds"]["time"] = json!({"min": 60, "at": 1});
        assert!(!on(&r), "off is off, also with a time");
        r["improve"] = Value::Null;
        assert!(on(&r) && on(&json!({"rounds": {"time": {"min": 60, "at": 1}}})));
        assert!(!on(&json!({})));
    }
    #[test]
    fn a_row_begins_once_and_a_new_time_begins_another() {
        let mut r = json!({"auto": {"on": true, "aim": "good"}, "rounds": {"new": true}});
        assert!(begins(&r) && !stands(&r));
        (r["rounds"]["n"], r["rounds"]["sid"]) = (json!(2), json!("a"));
        assert!(!begins(&r) && goes(&r, "a") && !goes(&r, "b"));
        r["rounds"]["over"] = json!("x");
        assert!(!begins(&r) && !stands(&r), "a small wish afterwards is a small wish");
        r["rounds"]["time"] = json!({"min": 40, "at": 100});
        assert!(begins(&r) && named(&r) == Some((100, 40)));
        r["rounds"]["used"] = json!(100);
        assert!(!begins(&r));
        r["rounds"]["again"] = json!(true);
        assert!(begins(&r));
    }
    #[test]
    fn what_is_open_in_another_chat_is_not_this_ones() {
        let r = json!({"board": [{"sid": "b", "status": "running"}, {"sid": "a", "status": "done"}],
            "subs": [{"id": "1", "parent": "a", "role": crate::played::NAME, "status": "working"}, {"id": "2", "parent": "a", "role": "maker", "status": "done"}], "queue": {"items": [{"sub": "2", "state": "ready"}]}});
        assert!(!busy(&r, "a") && busy(&r, "b") && queued(&r, "a", &["ready"]) && !queued(&r, "b", &["ready"]));
    }
    #[test]
    fn a_report_of_a_visitor_has_two_parts() {
        let r = "TRIP: the button is hidden.\n\n1. **WANT:** a cat that comes by.\nIt sits down.\nWANT: a letter in a bottle";
        let (a, b) = parts(r);
        assert_eq!(crate::played::trips(a), Some(vec!["the button is hidden.".to_string()]));
        assert_eq!(crate::second::listed(b, "WANT", "", 4).unwrap(), ["a cat that comes by. It sits down.", "a letter in a bottle"]);
        assert_eq!(parts("NOTHING IN THE WAY. I want: nothing").1, "");
        let n = notes(&json!({"trips": ["one"], "wants": ["two"]}));
        assert!(n.contains("In their way:\n- one") && n.contains("What they missed:\n- two"));
        assert!(notes(&Value::Null).is_empty());
    }
    #[test]
    fn a_round_says_what_it_is_for() {
        let (a, b) = (task(false, "", Some(7), false), task(true, "Somebody saw it", None, false));
        assert!(task(false, "", None, true).contains(GOOD) && !a.contains(GOOD));
        assert!(good("All is well.\n**Nothing more.**") && !good("There is nothing more to say about the boat."));
        assert!(a.contains("at least two new things") && a.contains("about 7 minutes") && !a.contains("last round"));
        assert!(b.contains("bring in nothing new") && b.contains("Somebody saw it") && !b.contains("two new things") && !b.contains("minutes for it"));
    }
    #[test]
    fn a_new_folder_is_one_without_work_in_it() {
        let d = std::env::temp_dir().join(format!("vabrik-rounds-{}", rand_hex(4)));
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::write(d.join("README.md"), "x").unwrap();
        assert!(empty(&d));
        std::fs::write(d.join("index.html"), "x").unwrap();
        assert!(!empty(&d) && !empty(&d.join("not there")));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn one_maker_is_one_who_writes() {
        let r = json!({"auto": {"shape": "one"}, "roster": [{"name": "maker", "permission": "run"}, {"name": "judge", "permission": "read"}]});
        assert_eq!(maker(&r), Some("maker"));
        let mut two = r.clone();
        two["roster"][1]["permission"] = json!("write");
        assert_eq!((maker(&two), maker(&json!({"roster": r["roster"]}))), (None, None));
    }
}
