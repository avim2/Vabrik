// How a model really does in a role: how much of its work was right at the first try, and how long a piece takes. Counted from what the
// project's tests (tested.rs) and its judge (judged.rs) said about each piece; what nobody looked at is not counted, and below five pieces
// nothing is said. It is kept with the task's record on the scoreboard (score.rs), on this PC only.
//
//   - The person sees it where a role's model is chosen, here and on the phone. Nothing is changed by it.
//   - The architect hears it with the board at the start of a turn, for the roles that are there. It is not in its standing prompt: that
//     would change with every task, and the maker would read the whole conversation anew each time.
use crate::util::*;
use serde_json::{Value, json};

/// fewer pieces than this say nothing
pub const LEAST: usize = 5;
/// ... of the newest ones: a model or a role that was changed since is not held to what was long ago
const NEWEST: usize = 40;

/// was this piece right, as far as anybody looked? What its own tests sent back to it while it worked does not count against it
fn right(s: &Value) -> Option<bool> {
    let judged = str_of(&s["judged"], "verdict");
    if s["override"].is_object() {
        return Some(true);
    }
    if judged == "REJECT" || crate::notes::rejected(s) || crate::tested::red(s) {
        return Some(false);
    }
    (judged == "APPROVE" || s["review"].is_object() || s["tested"]["state"] == json!("pass")).then_some(true)
}
/// the pieces of one task, in the order they were made: who made it, was it the task's first one of that role, was it right
pub fn pieces(subs: &[Value]) -> Vec<Value> {
    let mut seen: Vec<&str> = vec![];
    let mut out = vec![];
    for s in subs.iter().filter(|s| matches!(str_of(s, "status"), "done" | "refused" | "failed")) {
        let role = str_of(s, "role");
        // (two makers of one piece are both at their first try: twomakers.rs)
        let first = !seen.contains(&role) || (s["pair"]["no"] == json!(2) && seen.iter().filter(|r| **r == role).count() == 1);
        seen.push(role);
        let ms = s["ended"].as_u64().zip(s["started"].as_u64()).map(|(e, b)| e.saturating_sub(b));
        out.push(json!({"model": crate::notes::mkey(&s["model"]), "role": role, "first": first, "right": if s["status"] == json!("done") { json!(right(s)) } else { Value::Null }, "end": s["status"], "ms": ms}));
    }
    out
}

/// (right at the first try, of how many, milliseconds a piece takes)
pub fn count(records: &[Value], kind: &str, model: &str) -> (usize, usize, Option<u64>) {
    let l: Vec<&Value> = records.iter().rev().filter(|r| str_of(r, "kind") == kind).flat_map(|r| r["pieces"].as_array().into_iter().flatten()).filter(|p| str_of(p, "model") == model && p["first"] == json!(true) && p["right"].is_boolean()).take(NEWEST).collect();
    let mut ms: Vec<u64> = l.iter().filter_map(|p| p["ms"].as_u64()).collect();
    ms.sort_unstable();
    (l.iter().filter(|p| p["right"] == json!(true)).count(), l.len(), ms.get(ms.len() / 2).copied())
}
fn long(ms: u64) -> String {
    match (ms + 30_000) / 60_000 {
        0 => "less than a minute each".into(),
        1 => "about a minute each".into(),
        n => format!("about {} minutes each", n),
    }
}
/// "18 of 22 right at the first try, about 6 minutes each"
pub fn line(records: &[Value], kind: &str, model: &str) -> Option<String> {
    let (k, n, ms) = count(records, kind, model);
    (n >= LEAST).then(|| format!("{} of {} right at the first try{}", k, n, ms.map(|m| format!(", {}", long(m))).unwrap_or_default()))
}
/// the same for a role of this project. None: not enough is known
pub fn so_far(records: &[Value], rec: &Value, role: &Value) -> Option<String> {
    let kind = crate::score::role_kind(role, crate::board::contract_for(rec, str_of(role, "name")));
    line(records, kind, &crate::notes::mkey(&role["model"])).map(|t| format!("So far in {} work: {}", kind, t))
}
/// ... or why there is none
pub fn of_role(records: &[Value], rec: &Value, role: &Value) -> String {
    let kind = crate::score::role_kind(role, crate::board::contract_for(rec, str_of(role, "name")));
    let m = crate::notes::mkey(&role["model"]);
    so_far(records, rec, role).unwrap_or_else(|| match count(records, kind, &m).1 {
        0 => format!("Not measured yet in {} work", kind),
        n => format!("Too few pieces of {} work to say anything yet ({})", kind, n),
    })
}
/// what the architect hears with the board. Empty: nothing is known well enough
pub fn told(records: &[Value], rec: &Value) -> String {
    let l: Vec<String> = rec["roster"].as_array().into_iter().flatten().filter_map(|r| {
        let kind = crate::score::role_kind(r, crate::board::contract_for(rec, str_of(r, "name")));
        line(records, kind, &crate::notes::mkey(&r["model"])).map(|t| format!("{}: {}", str_of(r, "name"), t))
    }).collect();
    if l.is_empty() { String::new() } else { format!("How your roles did so far, measured on this PC: {}. Where two roles could do a task, take the one that does better; give a role that often needs a second try smaller tasks.", l.join("; ")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sub(role: &str, st: &str, more: Value) -> Value {
        let mut s = json!({"role": role, "status": st, "model": {"provider": "claude", "id": "m"}, "started": 1000, "ended": 361_000});
        more.as_object().into_iter().flatten().for_each(|(k, v)| s[k] = v.clone());
        s
    }
    #[test]
    fn what_was_looked_at_counts_once_for_each_task() {
        let l = pieces(&[
            sub("coder", "done", json!({"judged": {"verdict": "REJECT"}})),
            sub("coder", "done", json!({"judged": {"verdict": "APPROVE"}})),
            sub("judge", "done", json!({})),
            sub("coder", "stopped", json!({})),
        ]);
        assert_eq!(l.iter().map(|p| (str_of(p, "role").to_string(), p["first"].clone(), p["right"].clone())).collect::<Vec<_>>(), vec![("coder".into(), json!(true), json!(false)), ("coder".into(), json!(false), json!(true)), ("judge".into(), json!(true), Value::Null)]);
        // the owner said it is right after all; its tests passed; its tests failed; it declined
        for (s, want) in [(json!({"judged": {"verdict": "REJECT"}, "override": {"at": 1}}), json!(true)), (json!({"tested": {"state": "pass"}}), json!(true)), (json!({"tested": {"state": "fail"}}), json!(false)), (json!({}), Value::Null)] {
            assert_eq!(pieces(&[sub("coder", "done", s)])[0]["right"], want);
        }
        assert_eq!(pieces(&[sub("coder", "refused", json!({"judged": {"verdict": "APPROVE"}}))])[0]["right"], Value::Null);
    }
    #[test]
    fn a_few_pieces_say_nothing_and_old_ones_go_out_of_sight() {
        let rec = |right: bool| json!({"kind": "code", "pieces": [{"model": "claude/m", "role": "coder", "first": true, "right": right, "ms": 360_000}]});
        let mut l: Vec<Value> = (0..4).map(|_| rec(true)).collect();
        assert_eq!(line(&l, "code", "claude/m"), None);
        l.push(rec(false));
        assert_eq!(line(&l, "code", "claude/m").as_deref(), Some("4 of 5 right at the first try, about 6 minutes each"));
        assert_eq!((line(&l, "review", "claude/m"), line(&l, "code", "claude/other")), (None, None));
        l.extend((0..NEWEST).map(|_| rec(true)));
        assert_eq!(count(&l, "code", "claude/m").0, NEWEST);
        // records from before this was counted have no pieces
        assert_eq!(count(&[json!({"kind": "code", "model": {"provider": "claude", "id": "m"}})], "code", "claude/m").1, 0);
        assert_eq!((long(10_000).as_str(), long(65_000).as_str()), ("less than a minute each", "about a minute each"));
    }
    #[test]
    fn the_architect_hears_only_what_is_known() {
        let team = json!({"roster": [{"name": "coder", "model": {"provider": "claude", "id": "m"}, "permission": "write"}, {"name": "judge", "model": {"provider": "gemini", "id": "g"}, "permission": "read"}]});
        let l: Vec<Value> = (0..6).map(|_| json!({"kind": "code", "pieces": [{"model": "claude/m", "role": "coder", "first": true, "right": true, "ms": 60_000}]})).collect();
        let t = told(&l, &team);
        assert!(t.contains("coder: 6 of 6 right") && !t.contains("judge"), "{}", t);
        assert_eq!(told(&[], &team), "");
        assert_eq!(so_far(&l, &team, &team["roster"][0]).as_deref(), Some("So far in code work: 6 of 6 right at the first try, about a minute each"));
        assert_eq!(so_far(&l, &team, &team["roster"][1]), None);
        assert_eq!(of_role(&l, &team, &team["roster"][1]), "Not measured yet in review work");
    }
}
