// How much of the work the architect hands to its team. Its instructions said how to hand work over, but nowhere when, so it kept
// small jobs for itself. (The owner's friend, 28 Dec 2026: "how frequently or what is the condition for passing a task ... writing
// function signatures is a very menial task. I feel like it should have handed that off".) One of three, and the owner's own rule in
// their own words. It is a policy: a project's own, else the one for every project (policies.rs). The owner, the same day: "by default
// have the architect really only act as the architect instead of doing work itself, which was the design idea you and i had anyway".
use crate::util::*;
use serde_json::{Value, json};

pub const MUCH: [(&str, &str); 3] = [("little", "Only big jobs"), ("fair", "When it makes sense"), ("most", "Everything a role can do")];
pub const LONGEST: usize = 400;

pub fn norm(v: &Value) -> Result<Value, String> {
    let much = str_of(v, "much");
    if !v.is_object() || !MUCH.iter().any(|m| m.0 == much) {
        return Err("handOver is {much: little, fair or most, own: a rule in your own words}.".into());
    }
    let own: String = str_of(v, "own").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST).collect();
    Ok(json!({"much": much, "own": own}))
}
pub fn effect(v: &Value) -> String {
    let own = if str_of(v, "own").is_empty() { "" } else { " Your own rule comes first." };
    let t = match str_of(v, "much") {
        "little" => "The architect does most of the work itself and gives only big, separate jobs to the roles.",
        "most" => "The architect plans, checks and decides. Every job goes to a role if one can do it.",
        _ => "The architect gives routine work to the roles, also when it is small, and does itself only what is quicker done than explained.",
    };
    format!("{}{}", t, own)
}
/// what the architect (or the dispatcher, who hands everything over anyway) reads about it
pub fn told(v: &Value, me: &str) -> String {
    let mut s = String::new();
    if me != "dispatcher" {
        s.push_str("When to hand work over: ");
        s.push_str(match str_of(v, "much") {
            "little" => "do the work yourself and hand over only what is large and stands on its own.",
            "most" => "you are the architect, not a worker. Talking with the owner, the plan, the task board, the briefs, checking what comes back and the decisions are yours; the roles do the work. Do not write or change files, or read through many files, yourself while a role can do it. Small jobs go out too (function signatures, boilerplate, renames, tests, formatting): put several into one brief, and give them to the role with the fastest or cheapest model that is good enough. You do a job yourself only when no role can do it or roles have failed at it twice, and you say so in a line.",
            _ => "before each step, ask yourself whether a role could do it from a short brief. Routine work goes to a role even when it is small (function signatures, boilerplate, renames, tests for what already works, formatting, reading through many files), best to the one with the fastest or cheapest model that is good enough; put several small ones into one brief. Do yourself only what is done sooner than explained, and what needs this conversation. When in doubt, hand it over.",
        });
        s.push('\n');
    }
    if !str_of(v, "own").is_empty() {
        s.push_str(&format!("The owner's own rule for handing work over, which comes before everything else said about it here: {}\n", str_of(v, "own")));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn how_much_is_handed_over() {
        let v = norm(&json!({"much": "most", "own": "  Signatures and tests\n go to Sonnet "})).unwrap();
        assert_eq!(v, json!({"much": "most", "own": "Signatures and tests go to Sonnet"}));
        assert!(norm(&json!({"much": "all"})).is_err() && norm(&json!("most")).is_err());
        assert!(told(&v, "orchestrator").contains("the roles do the work") && told(&v, "orchestrator").ends_with("go to Sonnet\n"));
        assert_eq!(told(&json!({"much": "fair", "own": ""}), "dispatcher"), "");
        assert!(told(&v, "dispatcher").starts_with("The owner's own rule") && effect(&v).ends_with("comes first."));
        for m in MUCH {
            assert!(!effect(&json!({"much": m.0})).is_empty() && norm(&json!({"much": m.0})).is_ok());
        }
    }
}
