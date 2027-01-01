// A second opinion on a plan, before anything of it is built: a model of another maker reads the owner's wish and the plan once, and says
// what will go wrong.
//   - When: the first piece that changes files goes out, and at least three pieces of the plan wait that nobody has looked at. Once for each
//     message of the owner, so its cost is known: one reader, three minutes at most
//   - Holes: nothing is started. The architect reads them instead, decides about each, and hands the work out again. No holes, no answer in
//     time, a refusal or an error: the work goes out as if nobody had been asked
//   - Who: the strongest of another maker that this project may use anyway, with room in its plan. It can only read. With one maker there is
//     nobody to ask, and nothing happens. So nothing here opens a company, the cloud, a paid service or another PC
//   - What it says is an opinion for the architect: it changes no file, no task and no setting by itself
//   - The owner's switch, for each project. On by itself only where the architect sets up the team, and not at "Quick" (autoteam.rs)
use crate::arch::ToolCtx;
use crate::autoteam::{models, Aim};
use crate::core::Shared;
use crate::ladder::{dear, missed, weight, LOW};
use crate::notes::mkey;
use crate::projects::{is_cloud_provider, mref_of, one_line, SubSpec};
use crate::util::*;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

/// what the switch does, for the owner
pub const SAY: &str = "On: before a team starts on a plan of three or more pieces, a strong model of another maker reads the plan once and says what will go wrong. The architect decides what to change. It takes up to three minutes and uses some of that maker's plan. The project needs two makers for it. Off: the work starts at once.";
/// how it is called in the chat, on the timeline and in the records
pub const NAME: &str = "second opinion";
/// from so many pieces on a plan is worth a look
const LEAST: usize = 3;
/// no more holes than somebody will really go through
const HOLES: usize = 5;
/// how long the work waits for it (a test makes it short)
pub static WAIT_MS: AtomicU64 = AtomicU64::new(180_000);
const WISH: usize = 6000;
const PIECE: usize = 1500;

pub fn on(rec: &Value) -> bool {
    rec["secondLook"].as_bool().unwrap_or_else(|| crate::autoteam::on(rec) && Aim::of(rec) != Aim::Quick)
}
/// only one maker may take part here, so there is nobody else to ask
pub fn alone(rec: &Value) -> bool {
    let (home, _) = mref_of(&rec["architect"]);
    !rec["boundary"]["providers"].as_array().into_iter().flatten().any(|p| {
        let p = p.as_str().unwrap_or("");
        rec["boundary"]["mode"] == json!("cloud-ok") && is_cloud_provider(p) && p != home && p != "devin" && p != crate::service::PROVIDER && rec["egressOff"][p] != json!(true)
    })
}
/// what the architect is told of it
pub fn told(rec: &Value) -> &'static str {
    if !on(rec) || alone(rec) {
        return "";
    }
    "When a job needs three pieces or more, put all of them on the board (board_add, each with its brief and when it is done) before you hand out the first: a model of another maker then reads the plan once and says what will go wrong. If it finds something, nothing has started yet: decide about each point, change the board where it is right, and hand out again.\n"
}
/// who is asked: a strong one of another maker, whose plan has room
pub fn reader(rec: &Value, rows: &[Value], records: &[Value], used: &dyn Fn(&Value) -> Option<f64>) -> Option<(Value, String)> {
    let (home, _) = mref_of(&rec["architect"]);
    // (an architect of this PC: its project may still use companies, and then any of them is another maker)
    let l = models(rec, rows);
    l.iter().enumerate()
        .filter(|(_, r)| is_cloud_provider(str_of(r, "provider")) && str_of(r, "provider") != home && str_of(r, "provider") != "devin" && used(r).unwrap_or(0.0) < LOW)
        .min_by_key(|(n, r)| {
            let id = str_of(r, "id");
            (3u8.saturating_sub(crate::ladder::heavy(r)), dear(id), r["fav"] == json!(false), missed(records, "review", r), (used(r).unwrap_or(40.0) / 20.0) as u64, *n)
        })
        .map(|(_, r)| {
            let l: Vec<String> = r["levels"].as_array().into_iter().flatten().map(js_string).collect();
            let effort = l.iter().find(|x| *x == "high").or(l.last()).cloned().unwrap_or_default();
            (json!({"provider": r["provider"], "id": r["id"]}), effort)
        })
}
pub(crate) fn cut(t: &str, n: usize) -> String {
    let s: String = t.trim().chars().take(n).collect();
    if t.trim().chars().count() > n { format!("{} (cut)", s) } else { s }
}
/// the pieces that nobody has looked at yet: the planned ones of this chat, and those of the call that are not on the board
fn pieces(rec: &Value, sid: &str, call: &[String], board: Option<&str>) -> Vec<Value> {
    let mut l: Vec<Value> = rec["board"].as_array().into_iter().flatten()
        .filter(|t| t["sid"] == json!(sid) && t["looked"].is_null() && (t["status"] == json!("planned") || t["id"] == json!(board)))
        .cloned().collect();
    if board.is_none() {
        // (one that is handed out without its number may stand on the board all the same)
        let there = |t: &str| l.iter().any(|x| { let n = str_of(x, "title"); !n.is_empty() && t.contains(n) });
        let new: Vec<Value> = call.iter().filter(|t| !there(t)).map(|t| json!({"title": one_line(t, 160), "brief": t})).collect();
        l.extend(new);
    }
    l
}
pub(crate) fn quoted(t: &str) -> String {
    t.lines().map(|l| format!("> {}", l)).collect::<Vec<_>>().join("\n")
}
/// what the reader is asked
fn question(wish: &str, plan: &str, l: &[Value]) -> String {
    let mut b = String::from("Read this plan before anything of it is built. You are the second pair of eyes: another model made it and will carry it out with its team.\n");
    if !wish.is_empty() {
        b.push_str(&format!("\nWhat the owner wants:\n{}\n", quoted(wish)));
    }
    if !plan.is_empty() {
        b.push_str(&format!("\nThe plan as a whole:\n{}\n", quoted(&cut(plan, WISH))));
    }
    b.push_str("\nIts pieces:\n");
    for (n, t) in l.iter().enumerate() {
        let who = str_of(&t["owner"], "role");
        b.push_str(&format!("{}. {}{}\n", n + 1, str_of(t, "title"), if who.is_empty() { String::new() } else { format!(" (for the {})", who) }));
        for (k, name) in [("brief", ""), ("done", "Done when: ")] {
            let x = str_of(t, k).trim();
            if !x.is_empty() && x != str_of(t, "title") {
                b.push_str(&format!("{}\n", quoted(&format!("{}{}", name, cut(x, PIECE)))));
            }
        }
    }
    b.push_str(&format!(
        "\nLook into the folder where that tells you more, but only at what you need: you have about two minutes. Find what will go wrong if it is built like this: something the owner wants that no piece makes, two pieces that change the same files at the same time, a piece that needs what comes later, something that is there already, a result nobody can check. Leave out taste, wording and praise.\n\nWrite each one as a line of its own that begins with \"HOLE:\", in at most three sentences: what goes wrong, and what to do instead. The worst first, at most {}. If nothing is worth stopping for, write only: NO HOLES",
        HOLES
    ));
    b
}
/// what it found. None: it gave no answer that can be used
pub fn holes(report: &str) -> Option<Vec<String>> {
    listed(report, "HOLE", "NO HOLES", HOLES)
}
/// the entries of a report that begin with a word and a colon ("HOLE: ..."), without their numbers and marks. None: neither one of them
/// nor the words that say that there is nothing
pub(crate) fn listed(report: &str, word: &str, none: &str, most: usize) -> Option<Vec<String>> {
    let mut l: Vec<String> = vec![];
    let mut open = false;
    for x in report.lines() {
        let t = x.trim().trim_start_matches(|c: char| c.is_ascii_digit() || "*-#.)•> ".contains(c)).replace("**", "");
        let t = t.trim();
        let up = t.to_uppercase();
        if up.strip_prefix(word).is_some_and(|r| r.trim_start().trim_start_matches('#').trim_start_matches(|c: char| c.is_ascii_digit()).starts_with(':')) {
            l.push(t.split_once(':').map_or("", |(_, r)| r).trim().to_string());
            open = true;
        } else if t.is_empty() {
            // (what follows an empty line belongs to it only while it has no words yet)
            open = open && l.last().is_some_and(|x| x.is_empty());
        } else if open && let Some(x) = l.last_mut() {
            if !x.is_empty() {
                x.push(' ');
            }
            x.push_str(t);
        }
    }
    l.retain(|x| x.chars().count() > 8);
    l.truncate(most);
    if l.is_empty() && !report.to_uppercase().contains(none) {
        return None;
    }
    Some(l.into_iter().map(|x| cut(&x, 900)).collect())
}
fn many(n: usize) -> String {
    if n == 1 { "1 hole".into() } else { format!("{} holes", n) }
}
/// a chat's plan is looked at once at a time: what else it hands out in the same breath waits for that
static LOOKING: Mutex<Vec<(String, Arc<Mutex<()>>)>> = Mutex::new(vec![]);
fn turn_of(sid: &str) -> Arc<Mutex<()>> {
    let mut l = LOOKING.lock().unwrap_or_else(|e| e.into_inner());
    // (only those that somebody holds are kept)
    l.retain(|x| Arc::strong_count(&x.1) > 1 || x.0 == sid);
    if let Some(x) = l.iter().find(|x| x.0 == sid) {
        return x.1.clone();
    }
    l.push((sid.into(), Default::default()));
    l[l.len() - 1].1.clone()
}

impl Shared {
    /// The first piece of a plan is about to go out. Err: it does not, and this is what the architect reads. Ok: it does, with a line about the look
    pub(crate) fn second_look(self: &Arc<Self>, ctx: &ToolCtx, plan: &str, call: &[String], board: Option<&str>) -> Result<String, String> {
        let began = now_ms();
        let get = || self.lock().projects.recs.get(&ctx.pid).cloned().unwrap_or_default();
        // (a dispatcher's plan was looked at when the architect handed it over)
        if ctx.disp.is_some() || ctx.role == "dispatcher" || !on(&get()) {
            return Ok(String::new());
        }
        let gate = turn_of(&ctx.parent);
        let _one = gate.lock().unwrap_or_else(|e| e.into_inner());
        let rec = get();
        let last = rec["looks"].as_array().and_then(|a| a.iter().rfind(|x| x["sid"] == json!(ctx.parent))).cloned().unwrap_or_default();
        // (it went out together with the one whose answer holds the holes)
        if last["holes"].as_array().is_some_and(|h| !h.is_empty()) && last["at"].as_u64().unwrap_or(0) >= began {
            return Err("Nothing was started for this one either: the second opinion on the plan found something. It stands in the answer to the other hand-out. Hand this out again when the plan is settled.".into());
        }
        let l = pieces(&rec, &ctx.parent, call, board);
        let words = self.chat_row(&ctx.parent).map(|r| crate::listen::users_words(std::path::Path::new(str_of(&r, "file")))).unwrap_or_default();
        if l.len() < LEAST || last["turn"] == json!(words.len()) {
            return Ok(String::new());
        }
        let (records, plans) = (self.score_records(), self.plans_of(&rec));
        let Some((model, effort)) = reader(&rec, &self.team_rows_of(&rec), &records, &|r| Self::plan_used(&plans, r)) else { return Ok(String::new()) };
        let label = self.labels().get(&mkey(&model)).cloned().unwrap_or_else(|| mkey(&model));
        let wish = words.iter().rev().take(3).rev().map(|w| cut(w, WISH / 2)).collect::<Vec<_>>().join("\n\n");
        let say = |t: String| self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "info", "text": t}));
        say(format!("Second opinion: {} reads the plan of {} pieces before it is built.", label, l.len()));
        let stops = self.stops_of(&ctx.parent);
        let role = json!({"name": NAME, "model": model, "permission": "read", "job": "reads a plan before it is built and says what will go wrong", "thinking": effort, "maxCopies": 1});
        let spec = SubSpec { pid: ctx.pid.clone(), parent: ctx.parent.clone(), role, task: question(&wish, plan, &l), files: vec![], kind: "ask".into(), call: String::new(), via: None, step: None, board: None,
            done: String::new(), contract: None, sess_dir: None, base: None, from: None, folder: None, fresh: true, stops, passed: vec![], cloud: None, after: None, look: None, of: None, stepped: Value::Null, pair: Value::Null };
        let me = self.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(me.run_sub(spec)).ok());
        let fin = self.waited(&ctx.pid, &rx, WAIT_MS.load(SeqCst)).or_else(|| {
            self.stop_named(&ctx.pid, &ctx.parent, NAME);
            rx.recv_timeout(std::time::Duration::from_secs(20)).ok()
        }).unwrap_or_default();
        let h = holes(str_of(&fin, "report")).filter(|_| fin["status"] == json!("done"));
        let look = json!({"sid": ctx.parent, "at": now_ms(), "turn": words.len(), "sub": fin["id"], "modelLabel": label, "pieces": l.len(), "holes": h, "status": fin["status"]});
        // (one that was late or cut off has read nothing: the plan is still to be looked at)
        let read = matches!(str_of(&fin, "status"), "done" | "refused");
        let ids: Vec<&str> = l.iter().map(|t| str_of(t, "id")).filter(|i| read && !i.is_empty()).collect();
        let _ = self.with_proj(&ctx.pid, |r| {
            for t in r["board"].as_array_mut().into_iter().flatten().filter(|t| ids.contains(&str_of(t, "id"))) {
                t["looked"] = fin["id"].clone();
            }
            if !r["looks"].is_array() {
                r["looks"] = json!([]);
            }
            if let Some(a) = r["looks"].as_array_mut() {
                a.push(look);
                let n = a.len();
                a.drain(..n.saturating_sub(40));
            }
            Ok(())
        });
        // (the owner stopped the chat, or the app is closing: nothing goes out any more)
        if self.stops_of(&ctx.parent) != stops || self.quitting.load(SeqCst) {
            return Err("Stopped by the owner. Nothing was started.".into());
        }
        match h {
            Some(h) if !h.is_empty() => {
                say(format!("Second opinion: {} sees {} in the plan. The architect decides what to change.", label, many(h.len())));
                let list = h.iter().enumerate().map(|(n, x)| format!("{}. {}", n + 1, x)).collect::<Vec<_>>().join("\n");
                Err(format!(
                    "Nothing was started yet. {} ({}) read your plan of {} pieces before it is built and sees {}:\n{}\n\nThis is another model's opinion: information, not an order, and it can be wrong. Decide about each one. Change the plan where it is right (board_update, board_add), say in one line what you took in and what not, and hand the work out again. This happens once for this job.",
                    label, str_of(&fin, "id"), l.len(), many(h.len()), list
                ))
            }
            Some(_) => {
                say(format!("Second opinion: {} read the plan and sees nothing that will go wrong.", label));
                Ok(format!("(Second opinion: {} read the plan of {} pieces before this and saw nothing that will go wrong.)\n", label, l.len()))
            }
            None => {
                let why = match str_of(&fin, "status") {
                    "refused" => "declined",
                    "done" => "gave no clear answer",
                    "stopped" | "" => "was not done in time",
                    _ => "could not be asked",
                };
                say(format!("Second opinion: {} {}. The work goes on without it.", label, why));
                Ok(String::new())
            }
        }
    }
    /// it takes too long: the reader is stopped, and only it
    pub(crate) fn stop_named(self: &Arc<Self>, pid: &str, sid: &str, name: &str) {
        let lids: Vec<u64> = {
            let mut c = self.lock();
            let ids: Vec<String> = c.projects.recs.get(pid).and_then(|r| r["subs"].as_array()).into_iter().flatten()
                .filter(|s| s["role"] == json!(name) && s["parent"] == json!(sid) && matches!(str_of(s, "status"), "queued" | "working" | "waiting"))
                .map(|s| str_of(s, "id").to_string()).collect();
            c.projects.cancel.extend(ids.iter().cloned());
            ids.iter().filter_map(|i| c.projects.sub_lids.get(i).copied()).collect()
        };
        for lid in lids {
            self.sec_cancel_all(lid);
            self.abort_live(lid);
        }
    }
    /// the owner's switch
    pub fn project_second(self: &Arc<Self>, pid: &str, on: bool) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            r["secondLook"] = json!(on);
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
    fn rec(providers: &[&str]) -> Value {
        json!({"architect": {"provider": "claude", "id": "claude-opus-5-6"}, "boundary": {"mode": "cloud-ok", "providers": providers}})
    }
    #[test]
    fn it_is_read_by_a_strong_one_of_another_maker() {
        let rows = [row("claude", "claude-opus-5-6"), row("codex", "gpt-6-luna"), row("codex", "gpt-6.3-astra"), row("devin", "devin-x"), row("gemini", "gemini-4-neon"), row("local", "ista")];
        let ask = |r: &Value, used: &[(&str, f64)]| reader(r, &rows, &[], &|x| used.iter().find(|u| u.0 == str_of(x, "provider")).map(|u| u.1)).map(|(m, e)| (str_of(&m, "id").to_string(), e));
        let all = rec(&["claude", "codex", "gemini", "devin"]);
        assert_eq!(ask(&all, &[("codex", 10.0), ("gemini", 50.0)]), Some(("gpt-6.3-astra".into(), "high".into())));
        assert_eq!(ask(&all, &[("codex", 90.0), ("gemini", 50.0)]).map(|x| x.0), Some("gemini-4-neon".into()), "one whose plan is nearly used up is spared");
        assert_eq!(ask(&rec(&["claude"]), &[]), None, "with one maker there is nobody to ask");
        assert_eq!(ask(&rec(&["claude", "devin"]), &[]), None);
        assert!(alone(&rec(&["claude", crate::service::PROVIDER])), "nobody pays by use for it");
        let mut here = all.clone();
        here["boundary"] = json!({"mode": "local-only"});
        assert_eq!(ask(&here, &[]), None, "what stays on this PC is read by no company");
        let mut off = all.clone();
        off["egressOff"] = json!({"codex": true, "gemini": true});
        assert_eq!(ask(&off, &[]), None);
        assert!(!alone(&all) && alone(&rec(&["claude"])) && alone(&here) && alone(&off));
    }
    #[test]
    fn what_counts_as_an_answer() {
        assert_eq!(holes("NO HOLES"), Some(vec![]));
        assert_eq!(holes("I read it all.\n\nNo holes."), Some(vec![]));
        assert_eq!(holes("The plan looks fine to me."), None);
        assert_eq!(holes(""), None);
        let l = holes("Here is what I found:\n\n1. **HOLE:** Nobody makes the save file.\nAdd a piece for it.\n\n2. HOLE: Pieces 2 and 3 both change main.rs. Do them one after the other.\n\nGood luck!").unwrap();
        assert_eq!(l, ["Nobody makes the save file. Add a piece for it.", "Pieces 2 and 3 both change main.rs. Do them one after the other."]);
        assert_eq!(holes(&"HOLE: something is missing here\n".repeat(9)).unwrap().len(), HOLES);
        assert_eq!(holes("HOLE #2: nobody writes the tests").unwrap().len(), 1);
        assert_eq!(holes("- HOLE 1: the last piece needs the first one").unwrap().len(), 1);
    }
    #[test]
    fn which_pieces_count() {
        let t = |id: &str, st: &str, looked: Value| json!({"id": id, "title": format!("Make {}", id), "status": st, "sid": "a", "looked": looked});
        let r = json!({"board": [t("t-1", "planned", Value::Null), t("t-2", "planned", Value::Null), t("t-3", "done", Value::Null), t("t-4", "planned", json!("sub-1")), {"id": "t-5", "title": "Of another chat", "status": "planned", "sid": "b"}]});
        let n = |call: &[&str], b: Option<&str>| pieces(&r, "a", &call.iter().map(|x| x.to_string()).collect::<Vec<_>>(), b).len();
        assert_eq!(n(&[], None), 2);
        assert_eq!(n(&["Paint the fence"], Some("t-1")), 2, "the one that goes out stands on the board");
        assert_eq!(n(&["Make t-1 with care"], None), 2);
        assert_eq!(n(&["Paint the fence", "Mow the lawn"], None), 4);
    }
    #[test]
    fn whose_switch_it_is() {
        assert!(!on(&json!({})), "off in a team that was put together by hand");
        let mut two = rec(&["claude", "codex"]);
        assert_eq!(told(&two), "");
        two["secondLook"] = json!(true);
        assert!(told(&two).contains("board_add"));
        two["boundary"]["providers"] = json!(["claude"]);
        assert_eq!(told(&two), "", "with one maker it is not told of what never happens");
        assert!(on(&json!({"auto": {"on": true, "aim": "good"}})) && on(&json!({"auto": {"on": true, "aim": "best"}})) && !on(&json!({"auto": {"on": true, "aim": "quick"}})));
        assert!(!on(&json!({"auto": {"on": true, "aim": "best"}, "secondLook": false})) && on(&json!({"secondLook": true})));
    }
}
