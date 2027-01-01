// Stepping up: when a piece of work keeps failing, a stronger model takes it over.
//   - "Failing" is what somebody checked: its tests still fail after it had two tries at them (tested.rs), or the judge rejected the task's
//     work for the second time (judged.rs). Never after a refusal, never for what was broken before, never when a program is missing here
//   - First more effort for the same model, then a stronger one of the same maker, then another maker's. Only makers that the project may
//     use anyway, and none whose plan is nearly used up; so nothing here opens a company, the cloud, a paid service or another PC
//   - The next one begins with the files as they are, and hears what went wrong. Once for a piece, twice where the team aims at "Best"
//   - The owner's switch, for each project. On by itself only where the architect sets up the team (autoteam.rs)
use crate::autoteam::{models, Aim};
use crate::core::Shared;
use crate::ladder::{dear, weight, LOW};
use crate::notes::mkey;
use crate::projects::{is_cloud_provider, mref_of, SubSpec};
use crate::util::*;
use serde_json::{json, Value};
use std::sync::Arc;

/// what the switch does, for the owner
pub const SAY: &str = "On: when a piece fails its tests again and again, or the judge rejects it twice, the same model tries it with more effort, or a stronger model of the makers this project may use takes it over. That uses more of your plan. Off: the architect decides what to do.";
/// how often a worker gets back what its tests say before the next one takes over (without stepping up: tested.rs ROUNDS)
pub const TRIES: u64 = 2;
const EFFORTS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

pub fn on(rec: &Value) -> bool {
    rec["stepUp"].as_bool().unwrap_or_else(|| crate::autoteam::on(rec))
}
fn quick(rec: &Value) -> bool {
    crate::autoteam::on(rec) && Aim::of(rec) == Aim::Quick
}
/// how often a piece may be stepped up here
fn most(rec: &Value) -> usize {
    if crate::autoteam::on(rec) && Aim::of(rec) == Aim::Best { 2 } else { 1 }
}
#[derive(Debug, PartialEq, Clone)]
pub struct Rung {
    pub model: Value,
    pub label: String,
    pub effort: String,
    /// the same model, thinking harder
    pub same: bool,
}
/// Who comes after this role's model. `tried`: the models that had this piece already. `used`: percent of its plan
pub fn next(rec: &Value, rows: &[Value], records: &[Value], used: &dyn Fn(&Value) -> Option<f64>, role: &Value, tried: &[String]) -> Option<Rung> {
    let rows = models(rec, rows);
    let at = |w: &str| EFFORTS.iter().position(|x| *x == w).unwrap_or(3);
    let levels = |r: &Value| -> Vec<String> { r["levels"].as_array().into_iter().flatten().map(js_string).collect() };
    let me = mkey(&role["model"]);
    let own = rows.iter().find(|r| mkey(r) == me);
    let now = role["thinking"].as_str().filter(|t| !t.is_empty()).or(own.and_then(|r| r["effortDefault"].as_str())).unwrap_or("medium");
    let harder = |least: usize| own.and_then(|r| levels(r).into_iter().filter(|l| at(l) >= least && at(l) > at(now) && at(l) < at("max")).min_by_key(|l| at(l)).map(|e| Rung { model: role["model"].clone(), label: str_of(r, "label").into(), effort: e, same: true }));
    if let Some(r) = harder(at("high")).filter(|_| at(now) < at("high") || quick(rec)) {
        return Some(r);
    }
    if quick(rec) {
        return None;
    }
    let (home, id) = mref_of(&role["model"]);
    // (a model of this PC is no step below the usual one of a company: how strong it is nobody here knows)
    let mine = if home == "local" { 1 } else { weight(&id) };
    let best = rows.iter().enumerate()
        .filter(|(_, r)| is_cloud_provider(str_of(r, "provider")) && str_of(r, "provider") != "devin" && !tried.contains(&mkey(r)) && mkey(r) != me)
        .filter(|(_, r)| crate::ladder::heavy(r) >= 3.min(mine + 2) && used(r).unwrap_or(0.0) < LOW)
        .min_by_key(|(n, r)| {
            // (one that is stronger: of the same maker first. As strong already: somebody else's eyes first)
            let kin = str_of(r, "provider") == home;
            (kin != (mine < 3), dear(str_of(r, "id")), r["fav"] == json!(false), crate::ladder::missed(records, "code", r), (used(r).unwrap_or(40.0) / 20.0) as u64, *n)
        })
        .map(|(_, r)| {
            let l = levels(r);
            let e = l.iter().find(|x| at(x) >= at("high").max(at(now).min(5))).or(l.last()).cloned().unwrap_or_default();
            Rung { model: json!({"provider": r["provider"], "id": r["id"]}), label: str_of(r, "label").into(), effort: e, same: false }
        });
    best.or_else(|| harder(0))
}
/// the line about it, for the chat and the architect
pub fn line(s: &Value) -> Option<String> {
    let u = &s["stepped"];
    let from = u["from"].as_str()?;
    let to = str_of(s, "modelLabel");
    let e = str_of(s, "thinking");
    let e = if e.is_empty() || e == "off" { String::new() } else { format!(" with effort {}", e) };
    Some(match u["same"] == json!(true) {
        true => format!("Stepped up: {}, so {} goes on{}.", str_of(u, "why"), to, e),
        false => format!("Stepped up: {}, so {} takes over from {}{}.", str_of(u, "why"), to, from, e),
    })
}
fn failed(s: &Value) -> bool {
    crate::tested::red(s) || crate::notes::rejected(s) || s["judged"]["verdict"] == json!("REJECT")
}

impl Shared {
    /// what comes next for the piece `s`, when it keeps failing. `ahead`: only asked whether there would be somebody
    fn rung(&self, sp: &SubSpec, tried: &[Value]) -> Option<Rung> {
        let rec = self.lock().projects.recs.get(&sp.pid).cloned()?;
        let ok = on(&rec) && matches!(sp.kind.as_str(), "delegate" | "fan_out") && sp.board.is_some() && sp.cloud.is_none() && sp.of.is_none() && sp.folder.is_none() && sp.role["model"]["provider"] != json!("node");
        if !ok || tried.iter().filter(|s| s["stepped"].is_object()).count() >= most(&rec) {
            return None;
        }
        let (records, plans) = (self.score_records(), self.plans_of(&rec));
        let l: Vec<String> = tried.iter().map(|s| mkey(&s["model"])).collect();
        next(&rec, &self.team_rows_of(&rec), &records, &|r| Self::plan_used(&plans, r), &sp.role, &l)
    }
    /// every piece of this task so far
    fn tries(&self, sp: &SubSpec) -> Vec<Value> {
        let c = self.lock();
        let l = c.projects.recs.get(&sp.pid).and_then(|r| r["subs"].as_array());
        l.into_iter().flatten().filter(|s| s["board"].is_string() && s["board"] == json!(sp.board) && !matches!(str_of(s, "kind"), "ask" | "dispatch")).cloned().collect()
    }
    /// how often this worker gets back what its tests say
    pub(crate) fn test_rounds(&self, sp: &SubSpec) -> u64 {
        if self.rung(sp, &self.tries(sp)).is_some() { TRIES } else { crate::tested::ROUNDS }
    }
    /// A piece came back. Some: who takes it over, and with what
    pub(crate) fn step_up(self: &Arc<Self>, sp: &SubSpec, s: &Value, judge: Option<&Value>) -> Option<SubSpec> {
        let id = str_of(s, "id");
        // (called off while its judge looked at it: stopwork.rs)
        if self.find_sub(id).is_ok_and(|(_, x)| x["off"].is_object()) {
            return None;
        }
        if s["status"] != json!("done") || !s["worktree"].is_object() || self.stops_of(&sp.parent) != sp.stops || self.quitting.load(std::sync::atomic::Ordering::SeqCst) {
            return None;
        }
        let l = self.tries(sp);
        let s = l.iter().find(|x| x["id"] == json!(id))?;
        let (red, said) = (crate::tested::red(s), s["judged"]["verdict"] == json!("REJECT"));
        if !(red || said && l.iter().filter(|x| failed(x) && !x["lost"].is_object()).count() >= 2) {
            return None;
        }
        let r = self.rung(sp, &l)?;
        // (what the judge found is written down on the piece, and the next one reads it from there)
        if let Some(j) = judge.filter(|_| said) {
            let _ = self.judged_say(&sp.pid, s, j);
        }
        let from = str_of(s, "modelLabel");
        let what = crate::projects::one_line(str_of(&s["tested"], "what"), 90);
        let why = match red {
            true if what.is_empty() => format!("the tests of {}'s work kept failing", from),
            true => format!("the tests of {}'s work kept failing ({})", from, what),
            false => format!("{}'s work was rejected twice", from),
        };
        let mut role = sp.role.clone();
        role["model"] = r.model.clone();
        if !r.effort.is_empty() {
            role["thinking"] = json!(r.effort);
        }
        let stepped = json!({"from": from, "sub": id, "why": why, "same": r.same});
        let t = line(&json!({"stepped": stepped, "modelLabel": r.label, "thinking": r.effort})).unwrap_or_default();
        self.emit(json!({"t": "notice", "sid": sp.parent, "level": "info", "text": t}));
        Some(SubSpec { role, after: Some(id.into()), base: None, from: None, fresh: true, stepped, ..sp.clone() })
    }
    /// the owner's switch
    pub fn project_stepup(self: &Arc<Self>, pid: &str, on: bool) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            r["stepUp"] = json!(on);
            Ok(())
        })?;
        self.project_get(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(p: &str, id: &str) -> Value {
        json!({"provider": p, "id": id, "label": id, "enabled": true, "signin": "signed-in", "effortDefault": "high", "levels": ["low", "medium", "high", "xhigh", "max"]})
    }
    fn rows() -> Vec<Value> {
        vec![row("claude", "claude-mythos-5-2"), row("claude", "claude-opus-5-6"), row("claude", "claude-sonnet-5-6"), row("codex", "gpt-6.3-astra"), row("gemini", "gemini-4-neon"), json!({"provider": "local", "id": "qwen", "label": "Qwen", "enabled": true, "levels": []})]
    }
    fn rec(l: &[&str]) -> Value {
        json!({"boundary": {"mode": "cloud-ok", "providers": l}, "stepUp": true})
    }
    fn up(rec: &Value, model: (&str, &str), effort: &str, used: &[(&str, f64)], tried: &[&str]) -> String {
        let u = |r: &Value| used.iter().find(|x| x.0 == str_of(r, "provider")).map(|x| x.1);
        let role = json!({"name": "coder", "model": {"provider": model.0, "id": model.1}, "thinking": effort});
        next(rec, &rows(), &[], &u, &role, &tried.iter().map(|t| t.to_string()).collect::<Vec<_>>()).map(|r| format!("{} {}", r.model["id"].as_str().unwrap(), r.effort)).unwrap_or_default()
    }
    #[test]
    fn more_effort_then_a_stronger_one_then_somebody_else() {
        let both = rec(&["claude", "codex"]);
        let sonnet = ("claude", "claude-sonnet-5-6");
        assert_eq!(up(&both, sonnet, "medium", &[], &[]), "claude-sonnet-5-6 high");
        assert_eq!(up(&both, sonnet, "high", &[], &[]), "claude-opus-5-6 high");
        assert_eq!(up(&both, sonnet, "xhigh", &[], &[]), "claude-opus-5-6 xhigh");
        assert_eq!(up(&both, ("claude", "claude-opus-5-6"), "high", &[], &[]), "gpt-6.3-astra high");
        // (its plan is nearly used up; it had its turn already)
        assert_eq!(up(&both, sonnet, "high", &[("claude", 88.0)], &[]), "gpt-6.3-astra high");
        assert_eq!(up(&both, sonnet, "high", &[], &["claude/claude-opus-5-6", "codex/gpt-6.3-astra"]), "claude-mythos-5-2 high");
        // one of this PC goes to the usual or the strongest of a company that is allowed
        assert_eq!(up(&both, ("local", "qwen"), "", &[], &[]), "claude-opus-5-6 high");
    }
    #[test]
    fn it_opens_nothing() {
        let one = rec(&["claude"]);
        // the strongest of the only company: once more, thinking harder
        assert_eq!(up(&one, ("claude", "claude-opus-5-6"), "high", &[], &["claude/claude-mythos-5-2"]), "claude-opus-5-6 xhigh");
        assert_eq!(up(&one, ("claude", "claude-opus-5-6"), "xhigh", &[], &["claude/claude-mythos-5-2"]), "");
        let home = json!({"boundary": {"mode": "local-only"}, "stepUp": true});
        assert_eq!(up(&home, ("local", "qwen"), "", &[], &[]), "");
        let mut off = rec(&["claude", "codex"]);
        off["egressOff"] = json!({"codex": true});
        assert_eq!(up(&off, ("claude", "claude-opus-5-6"), "high", &[], &["claude/claude-mythos-5-2"]), "claude-opus-5-6 xhigh");
    }
    #[test]
    fn on_where_the_architect_sets_up_the_team_and_a_word_of_the_owner_wins() {
        let r = |auto: Value, own: Value| json!({"auto": auto, "stepUp": own});
        let team = json!({"on": true, "aim": "good"});
        assert!(!on(&json!({})) && on(&r(team.clone(), Value::Null)) && !on(&r(team.clone(), json!(false))) && on(&r(Value::Null, json!(true))));
        // Quick: only more effort
        let mut q = rec(&["claude", "codex"]);
        q["auto"] = json!({"on": true, "aim": "quick"});
        assert_eq!((up(&q, ("claude", "claude-sonnet-5-6"), "high", &[], &[]).as_str(), up(&q, ("claude", "claude-sonnet-5-6"), "xhigh", &[], &[]).as_str()), ("claude-sonnet-5-6 xhigh", ""));
        assert_eq!((most(&q), most(&json!({"auto": {"on": true, "aim": "best"}}))), (1, 2));
    }
    #[test]
    fn what_is_said() {
        let s = json!({"modelLabel": "Claude Opus 5.6", "thinking": "high", "stepped": {"from": "Claude Sonnet 5.6", "why": "Claude Sonnet 5.6's work was rejected twice", "same": false}});
        assert_eq!(line(&s).unwrap(), "Stepped up: Claude Sonnet 5.6's work was rejected twice, so Claude Opus 5.6 takes over from Claude Sonnet 5.6 with effort high.");
        assert_eq!(line(&json!({"modelLabel": "x"})), None);
    }
}
