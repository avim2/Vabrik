// The architect goes on while its team works. Until 0.2.5 a hand-out held the architect until its report was there. It could only start several by calling them in one message, nothing told it to, and what
// the owner wrote meanwhile reached it when the role was done.
//
//   - A hand-out runs beside the architect. A mistake in the call and a quick answer come back as before; else, as soon as a role has
//     a free place, the architect goes on and is told who works, who is free and which tasks have not started.
//   - `team_wait` brings the next report. What the owner writes ends the wait too: it stands right behind it in the conversation.
//   - A turn that ends while its team works does not end the work: the chat still counts as working, and what comes in later wakes the
//     architect with a message of Vabrik's own, in sight.
//   - Stop ends all of it; a paused project holds it (pause.rs).
//   - A role whose work a restart of Vabrik had cut off starts again (runs.rs). Its report comes the same way.
//   - Only for an architect of a company's. One on this PC takes turns with its team for the graphics card, so it waits as before; and a
//     dispatcher does too, whose architect may be woken by the owner.
use crate::arch::ToolCtx;
use crate::core::{Core, LiveKind, Shared};
use crate::projects::{one_line, SubSpec};
use crate::util::*;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

pub const WAIT: &str = "team_wait";
/// a mistake in the call is back by then
const SOON: u64 = 3_000;
/// a short question is worth waiting for
const ASKED: u64 = 45_000;
const MARK: &str = "(Vabrik: your team has something for you)";

/// one hand-out whose report the architect has not had yet
#[derive(Clone)]
pub struct Job {
    id: String,
    tool: String,
    /// the call's own number, as its sub-agents' records have it
    call: String,
    what: String,
    /// how many pieces it gave away
    n: u64,
    at: u64,
    /// its report is on the way to the architect as a message
    sent: bool,
    pub(crate) res: Option<Value>,
}

/// a message of Vabrik's own that brings a report, also behind a note that stands in front of it
pub fn marked(text: &str) -> bool {
    text.starts_with(MARK) || text.contains(&format!("\n{}", MARK))
}
/// the tools of a role: waiting for the team, and stopping what it does, are only there for one that goes on beside it
pub fn tools(role: &str, cloud: bool) -> Vec<&'static str> {
    crate::arch::role_tools(role).iter().copied().filter(|t| cloud || !matches!(*t, WAIT | crate::stopwork::TOOL)).collect()
}
/// what an architect is told about it
pub fn told(cloud: bool, disp: bool) -> String {
    let mut s = String::from(if disp {
        "Say in the plan which steps can run side by side: the dispatcher starts those together.\n"
    } else {
        "Side by side: whoever can be at work should be. Before you hand out one task, look for what else can start now, and start all of it in the same message, as several calls: different roles for different parts (the code, the models and the sounds of a game), or fan_out for copies of one role. One after the other only where a task needs another one's result, or where two would change the same files. Where two parts made side by side have to fit together, each brief says what the other one makes and that it is not there yet; trying them together is a task of its own afterwards.\n"
    });
    if cloud {
        s.push_str("Your team works beside you: a hand-out that takes longer comes back while the role still works, and names who is free. Hand out what can start, then call team_wait, which brings the next report. When a report is there, look again at what can start now. Do not do a role's work yourself because you are waiting, and do not end your turn to wait. What the owner writes meanwhile reaches you at once: act on it while the others work on. Work that is not wanted any more, or that began with a wrong brief, you stop with stop_work(id, why); it does not end by itself.\n");
    }
    s
}

fn of(rec: &Value, parent: &str, j: &Job) -> Vec<Value> {
    let mine = |s: &&Value| if j.call.is_empty() { s["kind"] == json!(j.tool) && s["created"].as_u64().unwrap_or(0) >= j.at } else { s["call"] == json!(j.call) };
    rec["subs"].as_array().into_iter().flatten().filter(|s| s["parent"] == json!(parent)).filter(mine).cloned().collect()
}
/// the free places of the team: (role, how many). A judge gets its work from Vabrik, and models of this PC take turns
fn free(rec: &Value, parent: &str, jobs: &[Job]) -> Vec<(String, u64)> {
    let at_work = |s: &&Value| matches!(str_of(s, "status"), "queued" | "working" | "waiting");
    let subs: Vec<&Value> = rec["subs"].as_array().into_iter().flatten().filter(at_work).collect();
    let roles: Vec<&Value> = rec["roster"].as_array().into_iter().flatten().collect();
    // (what was handed out a moment ago has no record yet)
    let soon = |r: &Value| jobs.iter().filter(|j| j.res.is_none() && r["name"] == json!(j.what)).map(|j| j.n.saturating_sub(of(rec, parent, j).len() as u64)).sum::<u64>();
    let used = |r: &Value| soon(r) + subs.iter().filter(|s| s["role"] == r["name"]).count() as u64;
    let here = |r: &Value| matches!(r["model"]["provider"].as_str(), None | Some("local"));
    let taken = roles.iter().any(|r| here(r) && used(r) > 0);
    roles
        .into_iter()
        .filter(|r| !crate::keeps::judges(str_of(r, "name")) && !(taken && here(r)))
        .filter_map(|r| {
            let n = r["maxCopies"].as_u64().unwrap_or(1).saturating_sub(used(r));
            (n > 0).then(|| (str_of(r, "name").to_string(), n))
        })
        .collect()
}
fn ago(ms: u64) -> String {
    match ms / 60_000 {
        0 => "just started".into(),
        1 => "for a minute".into(),
        n => format!("for {} minutes", n),
    }
}
/// who works on what, one line each
fn who(rec: &Value, parent: &str, jobs: &[Job], now: u64) -> Vec<String> {
    jobs.iter()
        .filter(|j| j.res.is_none())
        .flat_map(|j| {
            let l: Vec<String> = of(rec, parent, j)
                .iter()
                .filter(|s| matches!(str_of(s, "status"), "queued" | "working" | "waiting"))
                .map(|s| format!("{} on {} ({})", str_of(s, "role"), s["board"].as_str().or(s["id"].as_str().filter(|_| s["of"].is_null())).unwrap_or("its task"), if str_of(s, "status") == "queued" { "waits for its turn".into() } else { ago(now.saturating_sub(j.at)) }))
                .collect();
            if !l.is_empty() {
                l
            } else if of(rec, parent, j).is_empty() {
                vec![format!("{} ({})", j.what, ago(now.saturating_sub(j.at)))]
            } else {
                vec![format!("what the {} made is being looked at", j.what)]
            }
        })
        .collect()
}
/// how the team stands, for the architect
fn state(rec: &Value, parent: &str, jobs: &[Job], now: u64) -> String {
    let (work, free) = (who(rec, parent, jobs, now), free(rec, parent, jobs));
    let mut s = String::new();
    if work.is_empty() {
        s.push_str("Nobody is at work for you now.\n");
    } else {
        s.push_str(&format!("At work: {}.\n", work.join("; ")));
    }
    if jobs.iter().any(|j| j.res.is_some() && !j.sent) {
        s.push_str("A report is there already: team_wait brings it at once.\n");
    }
    if !free.is_empty() {
        s.push_str(&format!("Free now: {}.\n", free.iter().map(|(r, n)| if *n == 1 { r.clone() } else { format!("{} ({} places)", r, n) }).collect::<Vec<_>>().join(", ")));
    }
    let open: Vec<String> = rec["board"].as_array().into_iter().flatten().filter(|t| t["status"] == json!("planned")).take(8).map(|t| format!("{} ({})", str_of(t, "id"), one_line(str_of(t, "title"), 60))).collect();
    if !open.is_empty() {
        s.push_str(&format!("Not started yet: {}.\n", open.join("; ")));
    }
    s
}
/// several results as one
fn joined(l: Vec<Value>, tail: &str) -> Value {
    let all = |k: &str| l.iter().flat_map(|r| r[k].as_array().cloned().unwrap_or_default()).collect::<Vec<_>>();
    let text = l.iter().map(|r| str_of(r, "text").trim().to_string()).chain([tail.trim().to_string()]).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    json!({"text": text, "isError": l.len() == 1 && l[0]["isError"] == json!(true), "stop": l.iter().any(|r| r["stop"] == json!(true)), "taskIds": all("taskIds"), "subs": all("subs")})
}
/// this chat's team still has something for its architect
pub fn owes(c: &Core, id: &str) -> bool {
    c.projects.jobs.get(id).is_some_and(|l| !l.is_empty())
}

impl Shared {
    fn beside(&self, ctx: &ToolCtx) -> bool {
        ctx.role != "dispatcher" && crate::projects::is_cloud_provider(self.chat_pick(&ctx.parent).model["provider"].as_str().unwrap_or("local"))
    }
    /// how the team of this chat stands; what follows says what to do about it
    fn team_state(&self, ctx: &ToolCtx) -> String {
        let c = self.lock();
        let jobs = c.projects.jobs.get(&ctx.parent).cloned().unwrap_or_default();
        c.projects.recs.get(&ctx.pid).map(|r| state(r, &ctx.parent, &jobs, now_ms())).unwrap_or_default()
    }
    fn wrote(&self, ctx: &ToolCtx) -> bool {
        crate::queue::comes_in(&self.lock(), &ctx.parent)
    }
    fn wrote_text(&self, ctx: &ToolCtx) -> Value {
        json!({"text": format!("The owner has written to you: their message comes right behind this. Your team works on.\n{}Act on the message now: hand out more, stop what it makes needless (stop_work), then call team_wait.", self.team_state(ctx)), "isError": false, "taskIds": []})
    }
    /// a tool call of an architect's or a dispatcher's
    pub(crate) fn team_tool(self: &Arc<Self>, ctx: ToolCtx, p: &Value) -> Value {
        let tool = str_of(p, "tool").to_string();
        if tool == WAIT && ctx.role != "dispatcher" {
            return self.team_wait(&ctx);
        }
        let hands = matches!(tool.as_str(), "delegate" | "fan_out" | "ask");
        if !(hands || matches!(tool.as_str(), "dispatch" | "answer")) || !self.beside(&ctx) {
            return self.run_tool_as(&ctx, p);
        }
        let at = now_ms();
        let id = format!("j-{}", rand_hex(4));
        let what = match str_of(p, "role") {
            "" => "the dispatcher".to_string(),
            r => r.to_string(),
        };
        let n = if tool == "fan_out" { p["tasks"].as_array().map_or(1, |l| l.len() as u64) } else { 1 };
        let job = Job { id: id.clone(), tool: tool.clone(), call: str_of(p, "call").into(), what, n, at, sent: false, res: None };
        self.lock().projects.jobs.entry(ctx.parent.clone()).or_default().push(job);
        let ctx = Arc::new(ctx);
        {
            let (me, ctx, p, id) = (self.clone(), ctx.clone(), p.clone(), id.clone());
            std::thread::spawn(move || {
                let res = me.run_tool_as(&ctx, &p);
                if let Some(j) = me.lock().projects.jobs.get_mut(&ctx.parent).and_then(|l| l.iter_mut().find(|j| j.id == id)) {
                    j.res = Some(res);
                }
            });
        }
        // (a round the owner asked for is one they saw a card for: it is waited for)
        let may = hands && !p["at_once"].is_number();
        let soon = at + if tool == "ask" { ASKED } else { SOON };
        // since when somebody could start something (where that is the role that has just finished, its report is about to come)
        let mut open = None;
        loop {
            {
                let mut c = self.lock();
                let l = c.projects.jobs.entry(ctx.parent.clone()).or_default();
                match l.iter().position(|j| j.id == id) {
                    Some(i) if l[i].res.is_some() => return l.remove(i).res.unwrap_or_default(),
                    Some(_) => {}
                    None => return json!({"text": "Stopped.", "isError": true, "taskIds": []}),
                }
            }
            if now_ms() > at + SOON && self.wrote(&ctx) {
                return self.wrote_text(&ctx);
            }
            let room = |c: &Core| c.projects.recs.get(&ctx.pid).is_some_and(|r| !free(r, &ctx.parent, c.projects.jobs.get(&ctx.parent).map_or(&[], |l| &l[..])).is_empty());
            open = if may && room(&self.lock()) { open.or(Some(now_ms())) } else { None };
            if now_ms() > soon && open.is_some_and(|t| now_ms() >= t + SOON) {
                return json!({"text": format!("Started. It goes on beside you.\n{}What needs no result of the work that still runs can start now: hand it out, several calls in one message, but never two for the same files. When nothing else can start, call team_wait: it brings the next report.", self.team_state(&ctx)), "isError": false, "taskIds": []});
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    /// what has come in for this chat's architect, taken out of the list
    fn team_took(&self, parent: &str) -> (Vec<Value>, bool) {
        let mut c = self.lock();
        let Some(l) = c.projects.jobs.get_mut(parent) else { return (vec![], false) };
        let (done, left): (Vec<Job>, Vec<Job>) = l.drain(..).partition(|j| j.res.is_some() && !j.sent);
        let more = !left.is_empty();
        *l = left;
        if !more {
            c.projects.jobs.remove(parent);
        }
        (done.into_iter().filter_map(|j| j.res).collect(), more)
    }
    fn team_wait(self: &Arc<Self>, ctx: &ToolCtx) -> Value {
        loop {
            let (done, more) = self.team_took(&ctx.parent);
            if !done.is_empty() || !more {
                let tail = format!("{}{}", self.team_state(ctx), if more { "Hand out what can start now, then call team_wait again." } else { "" });
                return joined(done, &tail);
            }
            if self.wrote(ctx) {
                return self.wrote_text(ctx);
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    /// Stop: nobody waits for these reports any more
    pub(crate) fn team_off(&self, parent: &str) {
        self.lock().projects.jobs.remove(parent);
    }
    /// a role's work goes on after a restart: its report is one the architect waits for. The number it has in the list
    pub(crate) fn team_again(&self, sp: &SubSpec) -> Option<String> {
        let ctx = ToolCtx::lead(self, &sp.pid, &sp.parent);
        if sp.pid == crate::chats::PLAIN || !self.beside(&ctx) || self.chat_row(&sp.parent).is_none_or(|r| r["archived"] == json!(true)) {
            return None;
        }
        let id = format!("j-{}", rand_hex(4));
        let job = Job { id: id.clone(), tool: sp.kind.clone(), call: sp.call.clone(), what: str_of(&sp.role, "name").into(), n: 1, at: now_ms(), sent: false, res: None };
        self.lock().projects.jobs.entry(sp.parent.clone()).or_default().push(job);
        Some(id)
    }
    /// Vabrik was closed just as a report was on its way: it is brought again
    pub(crate) fn team_left(self: &Arc<Self>) {
        let mut c = self.lock();
        let l: Vec<(String, String)> = c.projects.recs.iter().flat_map(|(p, r)| r["sessions"].as_array().into_iter().flatten().map(|s| (p.clone(), js_string(s))).collect::<Vec<_>>()).collect();
        for (pid, sid) in l {
            let w = &c.index["chats"][&sid]["waiting"];
            let Some(text) = w["text"].as_str().filter(|_| w["failed"] == json!(true)).and_then(|t| t.strip_prefix(MARK)).map(|t| t.trim().to_string()) else { continue };
            c.index["chats"][&sid].as_object_mut().map(|r| r.remove("waiting"));
            let job = Job { id: format!("j-{}", rand_hex(4)), tool: "delegate".into(), call: String::new(), what: String::new(), n: 1, at: now_ms(), sent: false, res: Some(json!({"text": text, "isError": false})) };
            c.projects.jobs.entry(sid.clone()).or_default().push(job);
            self.save_index(&c);
            self.team_wakes(&pid, &sid);
        }
    }
    /// what a judge said of a piece whose worker had reported before Vabrik was closed (nothing: nobody has to hear of it)
    pub(crate) fn team_told(self: &Arc<Self>, sp: &SubSpec, job: Option<String>, said: &str) {
        let Some(job) = job else { return };
        if said.is_empty() {
            let mut c = self.lock();
            if let Some(l) = c.projects.jobs.get_mut(&sp.parent) {
                l.retain(|j| j.id != job);
                if l.is_empty() {
                    c.projects.jobs.remove(&sp.parent);
                }
            }
            return;
        }
        self.team_has(sp, &job, json!({"text": format!("Vabrik was closed while this was with the judge, and it was judged anew:\n{}", said.trim_end()), "isError": false, "taskIds": []}));
    }
    /// something became of work whose report the architect has read already: it hears of it, in a turn of its own when it is at rest
    pub(crate) fn team_news(self: &Arc<Self>, pid: &str, parent: &str, text: &str) {
        let sp = SubSpec { pid: pid.into(), parent: parent.into(), ..Default::default() };
        if let Some(job) = self.team_again(&sp) {
            return self.team_has(&sp, &job, json!({"text": text, "isError": false, "taskIds": []}));
        }
        // (a model of this PC has no team at work beside it: it gets a message)
        if self.chat_row(parent).is_some_and(|r| r["archived"] != json!(true)) && !self.project_paused(pid) {
            let (me, id, text) = (self.clone(), parent.to_string(), format!("{}\n\n{}", MARK, text));
            std::thread::spawn(move || me.chat_send(&id, &text, &[]));
        }
    }
    fn team_has(self: &Arc<Self>, sp: &SubSpec, job: &str, res: Value) {
        let there = self.lock().projects.jobs.get_mut(&sp.parent).and_then(|l| l.iter_mut().find(|j| j.id == job)).map(|j| j.res = Some(res));
        if there.is_some() {
            self.team_wakes(&sp.pid, &sp.parent);
        }
    }
    /// `more`: what a judge or a review said, and what follows from it
    pub(crate) fn team_again_over(self: &Arc<Self>, sp: &SubSpec, job: Option<String>, sub: &str, more: &str) {
        let (Some(job), Ok((_, s))) = (job, self.find_sub(sub)) else { return };
        let (role, board, st) = (str_of(&s, "role"), s["board"].as_str().unwrap_or("its task"), str_of(&s, "status"));
        let said = if st == "done" { crate::board::summary_of(str_of(&s, "report")) } else { one_line(str_of(&s, "error"), 300) };
        let text = format!("[{}] The work on {} that closing Vabrik had cut off went on by itself and is over ({}):\n{}\n(sub-agent id: {}. inspect shows the files and its tests.)\n{}", role, board, st, said, sub, more);
        self.team_has(sp, &job, json!({"text": text.trim_end(), "isError": st != "done", "stop": st == "refused", "taskIds": [s["taskId"]]}));
    }
    /// the architect's turn is over and its team is not: the next report starts a turn of its own
    pub(crate) fn team_wakes(self: &Arc<Self>, pid: &str, id: &str) {
        let (me, pid, id) = (self.clone(), pid.to_string(), id.to_string());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(400));
                let c = me.lock();
                // (Vabrik closes: what was cut off starts again with the next opening, and its report comes then)
                let Some(l) = c.projects.jobs.get(&id).filter(|_| !me.quitting.load(std::sync::atomic::Ordering::SeqCst)) else { return };
                // (a turn that runs has them itself, and comes by here again at its end)
                if crate::queue::at_work(&c, &id) || c.index["chats"][&id]["waiting"].is_object() {
                    return;
                }
                if l.iter().any(|j| j.res.is_some()) && c.projects.recs.get(&pid).is_some_and(|r| !crate::pause::is(r)) {
                    break;
                }
            }
            if me.team_declined(&pid, &id) {
                return;
            }
            let ctx = ToolCtx::lead(&me, &pid, &id);
            // (it stays in the list until the message is there: the chat is at work all the while, and no report gets lost)
            let mark = |is: bool| {
                let mut c = me.lock();
                let l = c.projects.jobs.get_mut(&id).map(|l| &mut l[..]).unwrap_or_default();
                let mut new = vec![];
                for j in l.iter_mut().filter(|j| j.res.is_some() && j.sent != is) {
                    j.sent = is;
                    new.push(j.res.clone().unwrap_or_default());
                }
                (new, l.iter().any(|j| j.res.is_none()))
            };
            let (done, more) = mark(true);
            if done.is_empty() {
                return;
            }
            let all = joined(done, &format!("{}{}", me.team_state(&ctx), if more { "Hand out what can start now, then call team_wait." } else { "" }));
            let sent = me.chat_send(&id, &format!("{}\n\n{}", MARK, str_of(&all, "text")), &[]);
            if sent.is_ok() {
                let mut c = me.lock();
                if let Some(l) = c.projects.jobs.get_mut(&id) {
                    l.retain(|j| !j.sent);
                    if l.is_empty() {
                        c.projects.jobs.remove(&id);
                    }
                }
            }
            if let Err(e) = sent {
                mark(false);
                me.emit(json!({"t": "notice", "sid": id, "level": "error", "text": format!("The architect did not get its team's report: {}", one_line(&e, 200))}));
            }
        });
    }
    /// a role declined its task while the architect was not at work: the owner hears of it, as after a turn (halts.rs), and their
    /// answer starts the next one, in which `team_wait` brings all reports
    fn team_declined(self: &Arc<Self>, pid: &str, id: &str) -> bool {
        let e = {
            let mut c = self.lock();
            let Some(why) = c.projects.halts.remove(id) else { return false };
            c.index["unread"][id] = json!({"kind": "failed", "at": now_ms(), "text": one_line(&why, 160), "early": true});
            let label = c.live_by_sid(id).map(|l| l.label.clone()).unwrap_or_default();
            self.save_index(&c);
            (json!({"t": "turn_over", "sid": id, "kind": "failed", "label": label, "early": true}), why)
        };
        self.emit(e.0);
        self.halt_put(pid, id, &e.1);
        true
    }
    /// for the board's digest at the start of a turn
    pub(crate) fn team_line(&self, pid: &str, parent: &str) -> String {
        if !owes(&self.lock(), parent) {
            return String::new();
        }
        format!("\nYour team, from before this turn:\n{}Call team_wait for the reports.\n", self.team_state(&ToolCtx::lead(self, pid, parent)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rec() -> Value {
        let r = |n: &str, p: &str, m: u64| json!({"name": n, "model": {"provider": p, "id": "x"}, "maxCopies": m, "permission": "run"});
        json!({
            "roster": [r("coder", "claude", 3), r("3d modeler", "codex", 1), r("judge", "gemini", 2), r("scribe", "local", 2), r("tester", "local", 1)],
            "subs": [{"id": "sub-1", "role": "coder", "status": "working", "parent": "s", "kind": "delegate", "call": "c1", "board": "t-1", "created": 1000}, {"id": "sub-0", "role": "3d modeler", "status": "done", "parent": "s", "kind": "delegate", "call": "c0"}],
            "board": [{"id": "t-1", "status": "running", "title": "code"}, {"id": "t-2", "status": "planned", "title": "a pine tree"}]
        })
    }
    fn job(call: &str, res: Option<Value>) -> Job {
        Job { id: format!("j-{}", call), tool: "delegate".into(), call: call.into(), what: "coder".into(), n: 1, at: 1000, sent: false, res }
    }
    #[test]
    fn who_is_free_and_who_is_not() {
        let mut r = rec();
        let name = |r: &Value, l: &[Job]| free(r, "s", l).into_iter().map(|(n, k)| format!("{} {}", n, k)).collect::<Vec<_>>();
        assert_eq!(name(&r, &[job("c1", None)]), ["coder 2", "3d modeler 1", "scribe 2", "tester 1"]);
        // handed out a moment ago, no record yet: three pieces take the last two places
        assert_eq!(name(&r, &[job("c1", None), Job { n: 3, ..job("c9", None) }]), ["3d modeler 1", "scribe 2", "tester 1"]);
        // one model of this PC works: another one would only wait for it
        r["subs"].as_array_mut().unwrap().push(json!({"role": "scribe", "status": "queued"}));
        assert_eq!(name(&r, &[]), ["coder 2", "3d modeler 1"]);
    }
    #[test]
    fn the_architect_hears_who_works_who_is_free_and_what_waits() {
        let s = state(&rec(), "s", &[job("c1", None)], 1000 + 35 * 60_000);
        assert!(s.contains("At work: coder on t-1 (for 35 minutes).") && s.contains("Free now: coder (2 places), 3d modeler, ") && s.contains("Not started yet: t-2 (a pine tree).") && !s.contains("judge"), "{}", s);
        let s = state(&rec(), "s", &[job("c1", Some(json!({})))], 2000);
        assert!(s.contains("Nobody is at work") && s.contains("team_wait brings it at once"), "{}", s);
    }
    #[test]
    fn reports_that_come_together_lose_nothing() {
        let v = joined(vec![json!({"text": "A", "isError": true, "taskIds": ["1"], "subs": [1]}), json!({"text": "B", "stop": true, "taskIds": ["2"], "subs": [2]})], "tail\n");
        assert_eq!(v, json!({"text": "A\n\nB\n\ntail", "isError": false, "stop": true, "taskIds": ["1", "2"], "subs": [1, 2]}));
        assert!(marked(&format!("{}\n\nx", MARK)) && !marked("x"));
    }
    #[test]
    fn only_one_that_goes_on_beside_its_team_can_wait_for_it() {
        assert!(tools("orchestrator", true).contains(&WAIT) && tools("architect", true).contains(&WAIT));
        assert!(tools("orchestrator", true).contains(&crate::stopwork::TOOL) && !tools("orchestrator", false).contains(&crate::stopwork::TOOL) && !tools("dispatcher", true).contains(&crate::stopwork::TOOL));
        assert!(!tools("orchestrator", false).contains(&WAIT) && !tools("dispatcher", true).contains(&WAIT) && !tools("sub", true).contains(&WAIT));
        assert!(told(true, false).contains("team_wait") && !told(false, false).contains("team_wait"));
    }
}
