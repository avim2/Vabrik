// Two makers, one winner: the piece of a plan that matters most is built twice at the same time, by the role's own model and by a strong one
// of another maker, and the better work is taken.
//   - Both get the same brief and a copy of their own; neither hears of the other
//   - Who wins: tests that pass beat tests that fail. When both pass (or there are none), a model that built neither reads both changes twice,
//     the second time in turned order. Only when it says the same both times does that count; else the smaller change is taken
//   - Only the winner goes on to the project's judge, the merge queue and the board. The other's branch stays, for the owner
//   - Nobody waits for ever: once one of them is done and its tests pass, the other gets as long again, at least ten minutes. (The first real
//     pair, 30 Dec 2026: one was done after 6 minutes, the other after 32, and lost)
//   - If one of them declines, that is the answer, as it always is: the other's work is not used in its place
//   - Only makers that the project may use anyway, and none whose plan is nearly used up. It costs about twice as much as one piece, and says so
//     before it starts: only where the architect marks a piece, at most one for each message of the owner
//   - The owner's switch, for each project. On by itself only where the architect sets up the team and may use the best (autoteam.rs)
use crate::arch::ToolCtx;
use crate::autoteam::{models, Aim};
use crate::core::Shared;
use crate::ladder::{dear, missed, weight, LOW};
use crate::notes::mkey;
use crate::projects::{is_cloud_provider, mref_of, one_line, SubSpec};
use crate::util::*;
use serde_json::{json, Value};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

/// what the switch does, for the owner
pub const SAY: &str = "On: the architect may mark the one piece that matters most. Two models of different makers then build it at the same time, and the better work is taken. That uses about twice as much of your plans as one piece, at most once for each message of yours. The project needs two makers for it. Off: every piece is built once.";
/// how the one that compares both works is called on the timeline and in the records
pub const NAME: &str = "choice of two";
const DIFF: usize = 30_000;
/// what the other one gets at least, once one of the two is done, in ms (a test makes it short)
pub static WAIT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(10 * 60_000);
/// until when a pair may work, by its key: only pairs of which one is done
static UNTIL: std::sync::Mutex<Vec<(String, u64)>> = std::sync::Mutex::new(vec![]);
const LATE: &str = "The other maker was done with this piece first";

/// one of a pair whose time is over: what is said of it. While its project rests (`rests` in ms), the time does not run
pub fn late(pair: &Value, rests: u64) -> Option<String> {
    let key = pair["key"].as_str()?;
    let mut l = UNTIL.lock().unwrap_or_else(|e| e.into_inner());
    let x = l.iter_mut().find(|x| x.0 == key)?;
    x.1 += rests;
    (now_ms() > x.1).then(|| format!("{}, and this one was not waited for any longer. What it had done until then stays on its branch.", LATE))
}
/// one of the two came to an end: from now on the time of the other one runs, if the work is good
fn first_done(key: &str, s: &Value, took: u64) {
    if s["status"] == json!("done") && s["worktree"].is_object() && !crate::tested::red(s) {
        let mut l = UNTIL.lock().unwrap_or_else(|e| e.into_inner());
        if !l.iter().any(|x| x.0 == key) {
            l.push((key.to_string(), now_ms() + took.max(WAIT_MS.load(SeqCst))));
        }
    }
}

pub fn on(rec: &Value) -> bool {
    rec["twoMakers"].as_bool().unwrap_or_else(|| crate::autoteam::on(rec) && Aim::of(rec) == Aim::Best)
}
/// what the architect is told of it
pub fn told(rec: &Value) -> &'static str {
    if !on(rec) || crate::second::alone(rec) {
        return "";
    }
    "For the one piece that everything else rests on, or that is hardest to get right, pass matters=true on delegate: two models of different makers build it at the same time in copies of their own, and Vabrik gives you the better work. That costs twice as much, so mark at most one piece for each message of the owner, and none that is routine.\n"
}
type Used<'a> = &'a dyn Fn(&Value) -> Option<f64>;
fn effort(r: &Value) -> String {
    let l: Vec<String> = r["levels"].as_array().into_iter().flatten().map(js_string).collect();
    l.iter().find(|x| *x == "high").or(l.last()).cloned().unwrap_or_default()
}
fn best(rec: &Value, rows: &[Value], records: &[Value], used: Used, kind: &str, not: &dyn Fn(&Value) -> bool, near: &[&str]) -> Option<Value> {
    let l = models(rec, rows);
    l.iter().enumerate()
        .filter(|(_, r)| is_cloud_provider(str_of(r, "provider")) && str_of(r, "provider") != "devin" && used(r).unwrap_or(0.0) < LOW && !not(r))
        .min_by_key(|(n, r)| {
            let id = str_of(r, "id");
            (near.contains(&str_of(r, "provider")), 3u8.saturating_sub(crate::ladder::heavy(r)), dear(id), r["fav"] == json!(false), missed(records, kind, r), (used(r).unwrap_or(40.0) / 20.0) as u64, *n)
        })
        .map(|(_, r)| json!({"model": {"provider": r["provider"], "id": r["id"]}, "label": r["label"], "thinking": effort(r)}))
}
/// the second maker for a role: a strong model of another maker
pub fn rival(rec: &Value, rows: &[Value], records: &[Value], used: Used, role: &Value) -> Option<Value> {
    let (home, _) = mref_of(&role["model"]);
    best(rec, rows, records, used, "code", &|r| str_of(r, "provider") == home, &[])
}
/// who compares the two: a strong model that built neither, of a third maker where there is one
pub fn umpire(rec: &Value, rows: &[Value], records: &[Value], used: Used, a: &Value, b: &Value) -> Option<Value> {
    let (pa, pb) = (mref_of(a).0, mref_of(b).0);
    best(rec, rows, records, used, "review", &|r| [mkey(a), mkey(b)].contains(&mkey(r)), &[&pa, &pb])
}
/// which one it takes, and what the other has that this one lacks
pub fn better(report: &str) -> Option<(u8, String)> {
    let after = |w: &str| report.lines().rev().map(|l| l.replace("**", "")).find_map(|l| {
        let t = l.trim().trim_start_matches(|c: char| "*-#> ".contains(c)).to_string();
        t.to_uppercase().starts_with(w).then(|| t.split_once(':').map(|x| x.1.trim().to_string()).unwrap_or_default())
    });
    let n = match after("BETTER:")?.chars().find(|c| c.is_ascii_digit())? {
        '1' => 1,
        '2' => 2,
        _ => return None,
    };
    Some((n, after("ALSO:").filter(|t| t.chars().count() > 8 && !t.to_lowercase().starts_with("nothing")).map(|t| one_line(&t, 400)).unwrap_or_default()))
}
/// pairs nobody decided about: the second one is put aside where the first one is there, or goes on
fn left(mut l: Vec<Value>) -> Vec<Value> {
    let open = |s: &Value, no: u64| s["pair"]["no"] == json!(no) && s["pair"]["with"].is_null() && !s["lost"].is_object();
    let lives = |s: &Value| s["status"] == json!("done") || s["resumable"] == json!(true);
    let firsts: Vec<Value> = l.iter().filter(|s| open(s, 1) && lives(s)).cloned().collect();
    for a in firsts {
        let Some(b) = l.iter().position(|s| open(s, 2) && s["board"] == a["board"] && s["call"] == a["call"]) else { continue };
        // (the owner pressed Stop: that was no closing, and nothing of it goes on by itself)
        if l[b]["status"] == json!("stopped") {
            continue;
        }
        // (one that is done counts more than one that was in the middle)
        let (win, lose) = if a["status"] != json!("done") && l[b]["status"] == json!("done") { (l[b]["id"].clone(), a["id"].clone()) } else { (a["id"].clone(), l[b]["id"].clone()) };
        for s in l.iter_mut() {
            if s["id"] == lose {
                (s["lost"], s["resumable"]) = (json!({"to": win, "why": "Vabrik was closed before they were compared"}), json!(false));
            } else if s["id"] == win && s["status"] == json!("done") {
                // (it goes to the judge and into the queue like any other: judged.rs, judge_again)
                s["judging"] = json!(true);
            }
        }
    }
    l
}
fn cut(t: &str) -> String {
    let s: String = t.chars().take(DIFF).collect();
    if t.chars().count() > DIFF { format!("{}\n(cut: the change goes on)", s) } else { s }
}
fn question(task: &str, done: &str, one: &str, two: &str) -> String {
    let q = |t: &str| t.lines().map(|l| format!("> {}", l)).collect::<Vec<_>>().join("\n");
    format!(
        "Two makers built the same piece, each without knowing of the other. Say which work the project should take. You read both changes below; the folder shows what they start from.\n\nWhat was asked:\n{}\n{}\nWork 1:\n```diff\n{}\n```\n\nWork 2:\n```diff\n{}\n```\n\nCompare them by what counts, in this order: does it do all of what was asked, does it work also where things go wrong, does it break nothing that was there, can the next one read and change it. Length, wording and the order they stand in here count for nothing. Say in at most five sentences what decides it. Then two lines:\nALSO: what the other work has that the better one lacks and should get, in one sentence, or: nothing\nBETTER: 1 or 2",
        q(task),
        if done.is_empty() { String::new() } else { format!("\nIt is done when:\n{}\n", q(done)) },
        cut(one),
        cut(two)
    )
}
/// the line about it, for the chat and the architect
pub fn line(s: &Value) -> Option<String> {
    let p = &s["pair"];
    let with = p["with"].as_str()?;
    Some(format!("Two makers: {} and {} each built this. Taken: {}, because {}.", str_of(s, "modelLabel"), with, str_of(s, "modelLabel"), str_of(p, "why")))
}
/// ... and at the work that was not taken
pub fn aside(s: &Value) -> Option<String> {
    s["lost"].is_object().then(|| format!("Two makers built this piece, and the other work ({}) was taken, because {}. This one stays on its branch.", str_of(&s["lost"], "to"), str_of(&s["lost"], "why")))
}

impl Shared {
    /// The architect marked a piece. Ok: who builds it too. Err: why it is built once, for the architect
    pub(crate) fn two_for(&self, ctx: &ToolCtx, role: &Value, tasks: usize, goes_on: bool) -> Result<Value, String> {
        let once = |why: &str| Err(format!("(matters=true: this was built once, for {}.)\n", why));
        let rec = self.lock().projects.recs.get(&ctx.pid).cloned().unwrap_or_default();
        if !on(&rec) {
            return once("\"Two makers\" is switched off in this project");
        }
        if tasks != 1 || goes_on || !matches!(str_of(role, "permission"), "write" | "run") || role["model"]["provider"] == json!("node") || crate::keeps::judges(str_of(role, "name")) {
            return once("only a new piece of a role that writes here can have two makers");
        }
        let folder = std::path::PathBuf::from(str_of(&rec, "folder"));
        if !(self.git_top(&folder) && crate::chain::git(&self.cfg, &["rev-parse", "--verify", "HEAD"], &folder).is_ok()) {
            return once("two makers need copies of their own, and this folder is no git repository");
        }
        let turn = self.owner_turn(&ctx.parent);
        let (records, plans) = (self.score_records(), self.plans_of(&rec));
        let Some(other) = rival(&rec, &self.team_rows_of(&rec), &records, &|r| Self::plan_used(&plans, r), role) else { return once("there is no strong model of another maker with room in its plan here") };
        let mine = self.with_proj(&ctx.pid, |r| {
            if r["pairs"].as_array().into_iter().flatten().any(|x| x["sid"] == json!(ctx.parent) && x["turn"] == json!(turn)) {
                return Ok(false);
            }
            if !r["pairs"].is_array() {
                r["pairs"] = json!([]);
            }
            if let Some(a) = r["pairs"].as_array_mut() {
                a.push(json!({"sid": ctx.parent, "turn": turn, "at": now_ms()}));
                let n = a.len();
                a.drain(..n.saturating_sub(40));
            }
            Ok(true)
        });
        if mine != Ok(true) {
            return once("one piece had two makers already since the owner's last message");
        }
        Ok(other)
    }
    /// how many messages the owner has sent in this chat
    pub(crate) fn owner_turn(&self, sid: &str) -> usize {
        self.chat_row(sid).map(|r| crate::listen::users_words(std::path::Path::new(str_of(&r, "file"))).len()).unwrap_or(0)
    }

    /// one piece, done by its role, or by two makers of whom one wins. With what it was done, and what came of it
    pub(crate) fn run_first(self: &Arc<Self>, mut sp: SubSpec) -> (SubSpec, Value) {
        let other = std::mem::take(&mut sp.pair);
        if !other.is_object() {
            let fin = self.run_open(&mut sp);
            return (sp, fin);
        }
        // (both at once, also where the role has one place only)
        let kept = sp.role["maxCopies"].clone();
        let places = json!(kept.as_u64().unwrap_or(1) + 1);
        let (key, from) = (rand_hex(6), now_ms());
        let mut two = SubSpec { fresh: true, pair: json!({"no": 2, "key": key}), ..sp.clone() };
        (two.role["model"], two.role["thinking"]) = (other["model"].clone(), other["thinking"].clone());
        sp.pair = json!({"no": 1, "key": key});
        (sp.role["maxCopies"], two.role["maxCopies"]) = (places.clone(), places);
        let name = |r: &Value| self.labels().get(&mkey(&r["model"])).cloned().unwrap_or_else(|| mkey(&r["model"]));
        self.emit(json!({"t": "notice", "sid": sp.parent, "level": "info", "text": format!("Two makers: {} and {} build the same piece at the same time, and the better work is taken. That uses about twice as much as one piece.", name(&sp.role), name(&two.role))}));
        // (what comes after it is an ordinary piece again)
        let after = |mut s: SubSpec| {
            (s.role["maxCopies"], s.pair) = (kept.clone(), Value::Null);
            s
        };
        let h = { let (me, mut s, k) = (self.clone(), two.clone(), key.clone()); std::thread::spawn(move || { let f = me.run_open(&mut s); first_done(&k, &f, now_ms().saturating_sub(from)); (s, f) }) };
        let a = self.run_open(&mut sp);
        first_done(&key, &a, now_ms().saturating_sub(from));
        let b = match h.join() {
            Ok((s, f)) => { two = s; f }
            Err(_) => json!({"status": "failed", "error": "the sub-agent thread failed"}),
        };
        UNTIL.lock().unwrap_or_else(|e| e.into_inner()).retain(|x| x.0 != key);
        if self.quitting.load(SeqCst) || self.stops_of(&sp.parent) != sp.stops {
            return (after(sp), a);
        }
        // (neither came to an end: that was no try, so the next piece may have two makers)
        if [&a, &b].iter().all(|s| s["status"] == json!("failed")) {
            let turn = self.owner_turn(&sp.parent);
            let _ = self.with_proj(&sp.pid, |r| {
                if let Some(l) = r["pairs"].as_array_mut() {
                    l.retain(|x| !(x["sid"] == json!(sp.parent) && x["turn"] == json!(turn)));
                }
                Ok(())
            });
        }
        let (first, why, also) = self.two_pick(&sp, &a, &b);
        let ((ws, win), (_, lose)) = if first { ((sp, a), (two, b)) } else { ((two, b), (sp, a)) };
        let fin = self.two_end(&ws, &win, &lose, &why, &also).unwrap_or(win);
        (after(ws), fin)
    }
    /// does the first one win, why, and what the other has besides
    fn two_pick(self: &Arc<Self>, sp: &SubSpec, a: &Value, b: &Value) -> (bool, String, String) {
        let say = |first: bool, why: &str| (first, why.to_string(), String::new());
        // (a refusal is the answer: another one's work does not take its place)
        if [a, b].iter().any(|s| s["status"] == json!("refused")) {
            return say(a["status"] == json!("refused"), "it declined the task, and that is final");
        }
        let done = |s: &Value| s["status"] == json!("done");
        let whole = |s: &Value| done(s) && s["worktree"].is_object();
        let not = |s: &Value| if done(s) { "the other one changed nothing" } else if str_of(s, "error").starts_with(LATE) { "it was done first, and the other one was not waited for any longer" } else { "the other one came to no end" };
        match (whole(a), whole(b)) {
            (true, true) => {}
            (false, true) => return say(false, not(a)),
            (true, false) => return say(true, not(b)),
            _ if done(a) || done(b) => return say(done(a), not(if done(a) { b } else { a })),
            // (what is there of it is of use to the next one)
            _ => {
                let some = |s: &Value| s["changed"].as_array().is_some_and(|c| !c.is_empty());
                return say(some(a) || !some(b), "neither of them came to an end");
            }
        }
        match (crate::tested::red(a), crate::tested::red(b)) {
            (false, true) => return say(true, "its tests pass and the other's fail"),
            (true, false) => return say(false, "its tests pass and the other's fail"),
            (true, true) => return say(true, "the tests of both fail, and this is the role's own model"),
            _ => {}
        }
        let diff = |s: &Value| self.sub_diff(str_of(s, "id")).map(|d| str_of(&d, "diff").to_string()).unwrap_or_default();
        let (da, db) = (diff(a), diff(b));
        let rec = self.lock().projects.recs.get(&sp.pid).cloned().unwrap_or_default();
        let (records, plans) = (self.score_records(), self.plans_of(&rec));
        if let Some(u) = umpire(&rec, &self.team_rows_of(&rec), &records, &|r| Self::plan_used(&plans, r), &a["model"], &b["model"]) {
            let role = json!({"name": NAME, "model": u["model"], "permission": "read", "job": "says which of two works is better", "thinking": u["thinking"], "maxCopies": 2});
            let ask = |one: &str, two: &str| {
                let s = SubSpec { role: role.clone(), task: question(&sp.task, &sp.done, one, two), files: vec![], kind: "ask".into(), board: None, done: String::new(), contract: None, sess_dir: None, base: None, from: None,
                    after: None, folder: None, fresh: true, passed: vec![], cloud: None, look: None, of: None, stepped: Value::Null, pair: Value::Null, ..sp.clone() };
                let me = self.clone();
                std::thread::spawn(move || me.run_sub(s))
            };
            let (x, y) = (ask(&da, &db), ask(&db, &da));
            let read = |h: std::thread::JoinHandle<Value>| h.join().ok().filter(|f| f["status"] == json!("done")).and_then(|f| better(str_of(&f, "report")));
            let (x, y) = (read(x), read(y));
            if let (Some((n, also)), Some((m, more))) = (x, y) && n + m == 3 {
                let label = str_of(&u, "label");
                return (n == 1, format!("{} compared both twice and took it each time", label), if also.is_empty() { more } else { also });
            }
        }
        say(da.chars().count() <= db.chars().count(), "nobody could say for sure which is better, and it is the smaller change")
    }
    /// The loser's work is put aside (its branch stays), and the winner says so
    fn two_end(self: &Arc<Self>, sp: &SubSpec, win: &Value, lose: &Value, why: &str, also: &str) -> Option<Value> {
        let (w, l) = (str_of(win, "id"), str_of(lose, "id"));
        self.sub_update(&sp.pid, l, |s| s["lost"] = json!({"to": w, "why": why}));
        let p = json!({"no": win["pair"]["no"], "with": lose["modelLabel"], "sub": l, "branch": lose["worktree"]["branch"], "why": why, "also": also});
        self.sub_update(&sp.pid, w, |s| s["pair"] = p);
        let fin = self.find_sub(w).ok()?.1;
        if let Some(tid) = &sp.board {
            // (the board tells of the work that was taken)
            let _ = self.with_proj(&sp.pid, |r| {
                for t in r["board"].as_array_mut().into_iter().flatten().filter(|t| t["id"] == json!(tid)) {
                    if let Some(a) = t["reports"].as_array_mut() {
                        a.retain(|x| x["sub"] != json!(l));
                    }
                }
                Ok(())
            });
            self.board_sub_end(&sp.pid, tid, &fin);
        }
        if fin["status"] == json!("done") {
            self.emit(json!({"t": "notice", "sid": sp.parent, "level": "info", "text": line(&fin).unwrap_or_default()}));
        }
        Some(fin)
    }
    /// Vabrik was closed before the two were compared: the role's own model goes on, and its work counts
    pub(crate) fn two_left(self: &Arc<Self>) {
        let pids: Vec<String> = self.lock().projects.recs.iter().filter(|(_, r)| r["pairs"].is_array()).map(|x| x.0.clone()).collect();
        for pid in pids {
            let _ = self.with_proj(&pid, |r| {
                let l = r["subs"].as_array_mut().map(std::mem::take).unwrap_or_default();
                r["subs"] = json!(left(l));
                Ok(())
            });
        }
    }
    /// what the architect reads of it beside the report
    pub(crate) fn two_text(&self, s: &Value) -> String {
        let Some(t) = line(s) else { return String::new() };
        let p = &s["pair"];
        let mut b = format!("({}", t);
        if let Some(x) = p["branch"].as_str() {
            b.push_str(&format!(" The other work stays on its branch {} and goes nowhere by itself.", x));
        }
        if !str_of(p, "also").is_empty() {
            b.push_str(&format!(" What the other one has besides, as the one that compared them sees it: {} If that is worth it, have it added.", str_of(p, "also")));
        }
        b + ")\n"
    }
    /// the owner's switch
    pub fn project_two(self: &Arc<Self>, pid: &str, on: bool) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            r["twoMakers"] = json!(on);
            Ok(())
        })?;
        self.project_get(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(p: &str, id: &str) -> Value {
        json!({"provider": p, "id": id, "label": id, "enabled": true, "signin": "signed-in", "fav": true, "levels": ["low", "medium", "high", "xhigh"]})
    }
    #[test]
    fn who_builds_it_too_and_who_compares() {
        let rows = [row("claude", "claude-opus-5-6"), row("claude", "claude-sonnet-5-6"), row("codex", "gpt-6-luna"), row("codex", "gpt-6.3-astra"), row("devin", "devin-x"), row("gemini", "gemini-4-neon")];
        let rec = |l: &[&str]| json!({"boundary": {"mode": "cloud-ok", "providers": l}});
        let role = json!({"name": "coder", "model": {"provider": "claude", "id": "claude-sonnet-5-6"}});
        let id = |v: Option<Value>| v.map(|v| str_of(&v["model"], "id").to_string());
        let none = |_: &Value| None;
        let all = rec(&["claude", "codex", "gemini", "devin"]);
        assert_eq!(id(rival(&all, &rows, &[], &none, &role)), Some("gpt-6.3-astra".into()));
        assert_eq!(id(rival(&all, &rows, &[], &|r| (str_of(r, "provider") == "codex").then_some(90.0), &role)), Some("gemini-4-neon".into()));
        assert_eq!(id(rival(&rec(&["claude", "devin"]), &rows, &[], &none, &role)), None);
        assert_eq!(id(rival(&json!({"boundary": {"mode": "local-only"}}), &rows, &[], &none, &role)), None);
        let (a, b) = (role["model"].clone(), json!({"provider": "codex", "id": "gpt-6.3-astra"}));
        assert_eq!(id(umpire(&all, &rows, &[], &none, &a, &b)), Some("gemini-4-neon".into()), "a third maker where there is one");
        assert_eq!(id(umpire(&rec(&["claude", "codex"]), &rows, &[], &none, &a, &b)), Some("claude-opus-5-6".into()), "else one that built neither");
    }
    #[test]
    fn what_it_says() {
        assert_eq!(better("The first forgets the empty file.\nALSO: it logs what it saved\n**BETTER: 2**"), Some((2, "it logs what it saved".into())));
        assert_eq!(better("ALSO: nothing\nBETTER: 1"), Some((1, String::new())));
        assert_eq!(better("Both are fine."), None);
        assert_eq!(better("BETTER: both"), None);
        let s = json!({"modelLabel": "Sonnet", "pair": {"with": "Astra", "why": "its tests pass and the other's fail"}});
        assert_eq!(line(&s).unwrap(), "Two makers: Sonnet and Astra each built this. Taken: Sonnet, because its tests pass and the other's fail.");
        assert!(line(&json!({"modelLabel": "Sonnet", "pair": {"no": 1}})).is_none());
    }
    #[test]
    fn the_second_one_gets_as_long_again() {
        let (p, q) = (json!({"no": 2, "key": "t-late"}), json!({"no": 2, "key": "t-soon"}));
        let good = json!({"status": "done", "worktree": {"branch": "b"}});
        // nothing runs while none is done, or when what is done is no good
        first_done("t-late", &json!({"status": "failed", "worktree": {}}), 0);
        first_done("t-late", &json!({"status": "done", "worktree": {}, "tested": {"state": "fail"}}), 0);
        first_done("t-late", &json!({"status": "done"}), 0);
        assert!(late(&p, 0).is_none() && late(&json!({"no": 1}), 0).is_none());
        // as long again as the first one took, at least ten minutes; the first one that is done sets it
        first_done("t-late", &good, 0);
        let at = |k: &str| UNTIL.lock().unwrap().iter().find(|x| x.0 == k).map(|x| x.1).unwrap();
        assert!(at("t-late") > now_ms() + 9 * 60_000 && at("t-late") <= now_ms() + 10 * 60_000);
        first_done("t-soon", &good, 40 * 60_000);
        assert!(at("t-soon") > now_ms() + 39 * 60_000);
        let was = at("t-soon");
        first_done("t-soon", &good, 0);
        // (a pause is not counted)
        assert!(late(&q, 5_000).is_none() && at("t-soon") == was + 5_000);
        UNTIL.lock().unwrap().iter_mut().find(|x| x.0 == "t-late").unwrap().1 = now_ms() - 1;
        assert!(late(&p, 0).unwrap().starts_with(LATE));
        UNTIL.lock().unwrap().retain(|x| !x.0.starts_with("t-"));
    }
    #[test]
    fn a_pair_that_nobody_compared() {
        let s = |id: &str, no: u64, st: &str| json!({"id": id, "board": "t-1", "call": "c", "pair": {"no": no}, "status": st, "resumable": st == "interrupted"});
        let l = left(vec![s("a", 1, "interrupted"), s("b", 2, "interrupted")]);
        assert!(l[0]["lost"].is_null() && l[0]["resumable"] == json!(true) && l[1]["lost"]["to"] == json!("a") && l[1]["resumable"] == json!(false), "the role's own model goes on");
        let l = left(vec![s("a", 1, "interrupted"), s("b", 2, "done")]);
        assert!(l[0]["lost"]["to"] == json!("b") && l[1]["judging"] == json!(true), "what is done is not thrown away");
        let l = left(vec![s("a", 1, "done"), s("b", 2, "done")]);
        assert!(l[0]["judging"] == json!(true) && l[1]["lost"]["to"] == json!("a"));
        let l = left(vec![s("a", 1, "failed"), s("b", 2, "interrupted")]);
        assert!(l[1]["lost"].is_null() && l[1]["resumable"] == json!(true), "alone it goes on");
        let l = left(vec![s("a", 1, "done"), s("b", 2, "stopped")]);
        assert!(l[0]["judging"].is_null() && l[1]["lost"].is_null(), "a Stop is no closing");
        let mut d = s("a", 1, "done");
        d["pair"]["with"] = json!("Astra");
        assert!(left(vec![d.clone()])[0]["judging"].is_null(), "one that was compared stays as it is");
    }
    #[test]
    fn whose_switch_it_is() {
        assert!(!on(&json!({})) && !on(&json!({"auto": {"on": true, "aim": "good"}})) && on(&json!({"auto": {"on": true, "aim": "best"}})) && on(&json!({"twoMakers": true})));
        assert_eq!(told(&json!({"twoMakers": true, "boundary": {"mode": "cloud-ok", "providers": ["claude"]}, "architect": {"provider": "claude", "id": "x"}})), "");
    }
}
