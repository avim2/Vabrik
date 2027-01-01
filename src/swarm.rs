// A big round: the owner asks for much at once ("swarm this", "burn my tokens on it"), and the architect hands out more copies of a role than the
// role's own number allows (`fan_out` with `at_once`).
//   - One card first: how many at once, on which model, how much of the plan is used, and where the round stops. Auto+ has no card.
//   - The stop holds in every mode, Auto+ too: before each copy starts, the plan is looked at, and past the owner's number none starts any more.
//     What is at work then finishes, so that no work is thrown away.
//   - Where nobody can say how much of a plan is used, the round cannot stop by itself: the card says so, and in Auto+ the role's own number holds.
//   - A round that has a stop and cannot see the plan any more starts nothing: a number from before is no answer.
//   - Only for a company's models. On this PC one model does the work, and more at once make each of them slower.
use crate::core::Shared;
use crate::projects::{mref_of, provider_name};
use crate::util::*;
use serde_json::{json, Value};
use std::sync::Arc;

pub const NAME: &str = "swarm";
/// so much of the week's limit may be used before a big round starts nothing more, until the owner sets another number
pub const STOP: u64 = 80;
/// never more than this at once, whatever is asked
pub const MOST: u64 = 32;

/// where a round ends, in the words of its card
pub fn ends_at(stop: u64) -> String {
    format!("Nothing new starts once it is {}%; what is at work then finishes.", stop)
}
/// the owner's number for this project
pub fn stop_of(rec: &Value) -> u64 {
    rec["swarmStop"].as_u64().unwrap_or(STOP).clamp(5, 100)
}
/// numbers older than this say nothing about now
const OLD: u64 = 5 * 60_000;
/// what is known of a plan, for one model of it
#[derive(Debug, PartialEq)]
enum Plan {
    /// so much of the week
    Week(f64),
    /// another limit is used up
    Out(String),
    Unknown,
}
/// the fullest of the limits by the week that count for this model (Claude has one of its own for Opus, say), or another one that is used up.
/// Paid extra use is no limit of the plan
fn plan_of(m: &Value, label: &str, now: u64) -> Plan {
    if m["full"].as_u64().is_none_or(|t| now.saturating_sub(t) > OLD) {
        return Plan::Unknown;
    }
    let label = label.to_lowercase();
    let used = |r: &Value| r["used"].as_f64().unwrap_or(0.0);
    let (mut week, mut out) = (None::<f64>, None);
    for r in m["rows"].as_array().into_iter().flatten() {
        let t = str_of(r, "t");
        if let Some(of) = t.strip_prefix(crate::plans::WEEK) {
            if of.strip_prefix(", ").is_none_or(|x| label.contains(&x.to_lowercase())) {
                week = Some(week.unwrap_or(0.0).max(used(r)));
            }
        } else if used(r) >= 99.0 && !t.starts_with("Extra") {
            out = out.or(Some(t.to_lowercase()));
        }
    }
    match (week, out) {
        (_, Some(t)) => Plan::Out(t),
        (Some(w), _) => Plan::Week(w),
        _ => Plan::Unknown,
    }
}
/// why a copy does not start
pub(crate) enum Full {
    Yes(String),
    /// nobody can say it now: worth another look
    Unseen(String),
}

impl Shared {
    fn plan_now(self: &Arc<Self>, pid: &str, parent: &str, role: &Value) -> Plan {
        let model = &role["model"];
        let (maker, id) = mref_of(model);
        if !crate::plans::MAKERS.contains(&maker.as_str()) {
            return Plan::Unknown;
        }
        let label = self.labels().get(&crate::notes::mkey(model)).cloned().unwrap_or(id);
        // (a test looks at what it wrote itself)
        let v = if self.cfg.test_mode { self.plans_view() } else { self.plans_look(60_000) };
        // (of the account that this work uses: accounts.rs)
        let v = crate::accounts::plans_as(v, &self.account_of_role(pid, parent, role));
        v["list"].as_array().and_then(|l| l.iter().find(|m| str_of(m, "maker") == maker)).map_or(Plan::Unknown, |m| plan_of(m, &label, now_ms()))
    }
    /// why a copy of a big round does not start any more. The number is the project's own, as it is now: it may be changed in the middle
    pub(crate) fn swarm_full(self: &Arc<Self>, pid: &str, parent: &str, role: &Value) -> Option<Full> {
        role["stopAt"].as_u64()?;
        let stop = self.lock().projects.recs.get(pid).map(stop_of).unwrap_or(STOP);
        let name = provider_name(&mref_of(&role["model"]).0);
        match self.plan_now(pid, parent, role) {
            Plan::Week(w) if w >= stop as f64 => Some(Full::Yes(format!("{:.0}% of this week's {} limit is used, and this round stops at {}%.", w.floor(), name, stop))),
            Plan::Week(_) => None,
            Plan::Out(t) => Some(Full::Yes(format!("The {} limit of {} is used up.", t, name))),
            Plan::Unknown => Some(Full::Unseen(format!("Vabrik cannot see how much of the {} plan is used right now, and this round stops at {}%.", name, stop))),
        }
    }
    /// the number on the card or in the settings, and nothing else of the project
    pub fn swarm_stop_set(self: &Arc<Self>, pid: &str, n: u64) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            r["swarmStop"] = json!(n.clamp(5, 100));
            Ok(())
        })?;
        Ok(json!({"ok": true}))
    }
    /// a task of a big round goes on with another model (passon.rs): its own plan counts now, and where nobody can measure that, the role's own number
    pub(crate) fn swarm_refit(self: &Arc<Self>, rec: &Value, role: &mut Value) {
        if role["big"] != json!(true) {
            return;
        }
        if self.plan_now(str_of(rec, "id"), "", role) != Plan::Unknown {
            role["stopAt"] = json!(stop_of(rec));
            return;
        }
        let own = rec["roster"].as_array().and_then(|a| a.iter().find(|r| str_of(r, "name") == str_of(role, "name"))).and_then(|r| r["maxCopies"].as_u64()).unwrap_or(1);
        (role["maxCopies"], role["stopAt"], role["big"]) = (json!(own), Value::Null, Value::Null);
    }
    /// the architect wants `many` copies of `role` at once for `tasks` tasks. Ok: how many it gets, where the round stops, and what it is told
    pub(crate) fn swarm_ask(self: &Arc<Self>, pid: &str, sid: &str, role: &Value, tasks: usize, many: u64) -> Result<(u64, Option<u64>, String), String> {
        let own = role["maxCopies"].as_u64().unwrap_or(1).max(1);
        let many = many.min(MOST).min(tasks as u64);
        let keep = |why: &str| Ok((own, None, format!("({} Vabrik ran {} at once, as the role is set.)\n", why, own)));
        if many <= own {
            return Ok((own, None, String::new()));
        }
        let (maker, id) = mref_of(&role["model"]);
        if maker == "local" || maker == "node" {
            return keep("More at once does not make a model on a PC of the owner's faster.");
        }
        let label = self.labels().get(&crate::notes::mkey(&role["model"])).cloned().unwrap_or(id);
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let dir = std::path::PathBuf::from(str_of(&rec, "folder"));
        if str_of(role, "permission") != "read" && !(self.git_top(&dir) && crate::chain::git(&self.cfg, &["rev-parse", "--verify", "HEAD"], &dir).is_ok()) {
            return keep("Only one copy at a time can change files in a folder that is not a git repository.");
        }
        let (week, other) = match self.plan_now(pid, sid, role) {
            Plan::Week(w) => (Some(w), None),
            Plan::Out(t) => (None, Some(t)),
            Plan::Unknown => (None, None),
        };
        let stop = stop_of(&rec);
        if let Some(why) = week.filter(|w| *w >= stop as f64).map(|w| format!("{:.0}% of this week's {} limit is used, and a big round stops at {}%.", w.floor(), provider_name(&maker), stop)).or(other.map(|t| format!("The {} limit of {} is used up.", t, provider_name(&maker)))) {
            return Err(format!("{} Nothing was started. Tell the owner; they can change that number in the project's settings, or you hand out less.", why));
        }
        let (lid, plus) = {
            let c = self.lock();
            let lid = c.by_sid.get(sid).copied().ok_or("the chat is gone")?;
            (lid, c.lives.get(&lid).is_some_and(|l| self.plus_now(&c, l)))
        };
        if plus {
            return if week.is_some() { Ok((many, Some(stop), String::new())) } else { keep("How much of the plan is used is not known here.") };
        }
        let used = match week {
            Some(w) => format!("{:.0}% of this week's {} limit is used now. {}", w.floor(), provider_name(&maker), ends_at(stop)),
            None => format!("Vabrik cannot see how much of your {} plan is used, so this round does not stop by itself.", provider_name(&maker)),
        };
        let what = format!("{} at once on {}", many, label);
        let body = format!("{} tasks for the role \"{}\", {} of them side by side. Usually it is {}.\nThis uses up your plan much faster than one after the other.\n{}\nStop in this chat ends all of them at once.", tasks, str_of(role, "name"), many, own, used);
        let card = json!({"id": format!("own-{}", rand_hex(6)), "tool": NAME, "input": {"question": format!("{}:\n{}", what, body), "what": what, "body": body, "pid": pid, "stop": week.map(|_| stop)},
            "cwd": str_of(&rec, "folder"), "at": now_ms(), "warn": [], "always": null, "never": "A big round is asked about each time."});
        if self.own_card(lid, &card, None) != "allow" {
            return Err(format!("The owner did not want so many at once. Nothing was started. Hand the tasks out without at_once ({} at once), if they still want the work done.", own));
        }
        // (the number may have been changed on the card)
        let stop = self.lock().projects.recs.get(pid).map(stop_of).unwrap_or(stop);
        Ok((many, week.map(|_| stop), String::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_fullest_week_counts_and_a_used_up_hour_too() {
        let now = 10_000_000;
        let r = |t: &str, u: f64| json!({"t": t, "used": u});
        let of = |rows: &[Value], age: u64| plan_of(&json!({"rows": rows, "full": now - age}), "Claude Opus 5.6", now);
        assert_eq!(of(&[r("5 hours", 40.0), r("This week", 61.5), r("This week, Opus", 83.0)], 0), Plan::Week(83.0));
        // (another model's own week is not this one's, and paid extra use is no limit)
        assert_eq!(of(&[r("This week", 61.5), r("This week, Sonnet", 100.0), r("Extra usage", 100.0)], 0), Plan::Week(61.5));
        assert_eq!(of(&[r("5 hours", 99.4), r("This week", 10.0)], 0), Plan::Out("5 hours".into()));
        // (nothing known, or known too long ago)
        assert_eq!((of(&[], 0), of(&[r("This week", 10.0)], OLD + 1)), (Plan::Unknown, Plan::Unknown));
        assert_eq!(plan_of(&json!({"rows": [r("This week", 10.0)]}), "", now), Plan::Unknown);
        assert_eq!((stop_of(&json!({})), stop_of(&json!({"swarmStop": 95})), stop_of(&json!({"swarmStop": 1}))), (80, 95, 5));
    }
}
