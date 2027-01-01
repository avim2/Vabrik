// Three words become a brief. Where the architect sets up the team itself (autoteam.rs) and no person wrote a brief, it writes down first what
// the thing will be: what it is, what its first version can do, how it looks, what is left out, and the steps with which somebody sees that
// it works. Everybody on the team then builds the same thing, and the person can change it before it is there.
//
//   - It is taken without a press only where the chat works by itself (Auto and higher) and only as long as no person wrote or accepted a
//     brief. One of theirs is never written over: the architect proposes, as before (board.rs).
//   - It is in sight: a card in the chat with what it will be, and the project's Memory page, where a change by hand makes it the person's.
//   - What the architect decided itself is marked as such, so that nobody takes it for something the person said.
use crate::autoteam::on;
use crate::board::MAX_BRIEF;
use crate::core::{LiveKind, Shared};
use crate::freedom::Freedom;
use crate::arch::ToolCtx;
use crate::projects::one_line;
use crate::util::{js_string, now_ms, str_of};
use serde_json::{json, Value};
use std::path::PathBuf;

pub const NAME: &str = "propose_brief";
/// how an answer begins that says the brief was taken as it is
pub const TAKEN: &str = "Taken: ";
const MAX_STEPS: usize = 8;

/// is the brief the architect's to write? No person wrote or accepted one
pub fn its_own(rec: &Value) -> bool {
    on(rec) && (str_of(rec, "brief").trim().is_empty() || rec["briefBy"] == json!("architect"))
}
/// the steps with which somebody sees that it works: short, in order, without their numbers
pub fn steps(v: &Value) -> Vec<String> {
    let l: Vec<String> = match v {
        Value::Array(a) => a.iter().map(js_string).collect(),
        // (some programs hand a list over as words)
        Value::String(s) => serde_json::from_str::<Vec<String>>(s).unwrap_or_else(|_| s.lines().map(String::from).collect()),
        _ => vec![],
    };
    let bare = |s: &str| {
        let t = s.trim();
        let n = t.trim_start_matches(|c: char| c.is_ascii_digit());
        let n = if n.len() < t.len() { n.strip_prefix(['.', ')']).unwrap_or(t) } else { t.strip_prefix("- ").unwrap_or(t) };
        one_line(n.trim(), 160)
    };
    l.iter().map(|s| bare(s)).filter(|s| !s.is_empty()).take(MAX_STEPS).collect()
}
/// what the architect reads about it
pub fn told(rec: &Value) -> &'static str {
    match (its_own(rec), str_of(rec, "brief").trim().is_empty()) {
        (true, true) => {
            "\nThis project has no brief yet, and nobody will write one but you. Before team_plan, call propose_brief. Write it for somebody who does not build software, in short lines:\n\
- What it is and for whom, in one sentence.\n\
- What the first version can do: three to seven things, each of them something a person can see or do.\n\
- How it looks and feels.\n\
- What can come next, once the first version stands: five to eight things, the best first, each of them something a person would notice (something to find out, a goal, a surprise, a better look, a step less). Leave out for good only what the owner does not want.\n\
Everything the owner said stands in it as they said it. What they left open you decide yourself, well, and mark the line with (my choice). Ask the owner first only when two readings of their words would lead to two different things.\n\
In `try` put three to six short steps, in order, with which somebody who opens it sees that it works.\n\
The owner sees it as a card and may change it. The work goes on meanwhile.\n"
        }
        (true, false) => "\nThe brief is yours to keep: when the owner changes what it is to be, call propose_brief again with the whole new text and the whole new `try`, before anybody builds the change.\n",
        _ => "",
    }
}
/// a brief that was taken, as the chat shows it: is it the first one, its lines (each with: is it a heading), the steps to try
pub type Kept = (bool, Vec<(String, bool)>, Vec<String>);
/// ... from the tool's own answer and what it was given
pub fn kept(tool: &str, args: &Value, result: &str) -> Option<Kept> {
    if tool.rsplit("__").next()? != NAME {
        return None;
    }
    let rest = result.strip_prefix(TAKEN)?;
    let line = |l: &str| {
        let head = l.starts_with('#') || l.starts_with("**") && l.trim_end_matches(':').ends_with("**") && l.matches("**").count() == 2;
        let t = l.trim_start_matches('#').trim();
        (t.strip_prefix("- ").or(t.strip_prefix("* ")).unwrap_or(t).replace("**", ""), head)
    };
    let l: Vec<(String, bool)> = str_of(args, "text").lines().map(str::trim).filter(|l| !l.is_empty()).map(line).filter(|l| !l.0.is_empty()).take(60).collect();
    (!l.is_empty()).then(|| (rest.starts_with("the first"), l, steps(&args["try"])))
}

impl Shared {
    /// the architect's brief is taken as it is, or None where a person decides about it
    pub(crate) fn brief_taken(&self, ctx: &ToolCtx, text: &str, tries: &[String]) -> Result<Option<String>, String> {
        let pid = ctx.pid.as_str();
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        if ctx.disp.is_some() || ctx.sub.is_some() || !its_own(&rec) {
            return Ok(None);
        }
        let free = {
            let c = self.lock();
            let (dir, shut) = (PathBuf::from(str_of(&rec, "folder")), crate::freedom::locked(&c.projects, pid));
            crate::freedom::holds(&self.cfg, &dir, shut, self.freedom_of(&c, Some(&LiveKind::Orch { pid: pid.into() }), &ctx.parent))
        };
        if free < Freedom::Auto {
            return Ok(None);
        }
        let first = str_of(&rec, "brief").trim().is_empty();
        self.with_proj(pid, |r| {
            // (a person may have written one in this very moment)
            if !its_own(r) {
                return Err("The owner wrote a brief of their own meanwhile. Read it with board_list and follow that one.".into());
            }
            if !r["briefHistory"].is_array() {
                r["briefHistory"] = json!([]);
            }
            let old = r["brief"].clone();
            r["briefHistory"].as_array_mut().unwrap().push(json!({"at": now_ms(), "by": "architect", "before": old}));
            r["brief"] = json!(text.chars().take(MAX_BRIEF).collect::<String>());
            (r["briefBy"], r["briefUpdated"], r["try"]) = (json!("architect"), json!(now_ms()), json!(tries));
            Ok(())
        })?;
        self.write_roster_file(pid);
        self.emit_projects();
        Ok(Some(format!("{}{} brief of this project. Everybody on the team reads it from now on, and the owner sees it. Go on with {}.", TAKEN, if first { "the first" } else { "the new" }, if first { "team_plan" } else { "the work" })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(auto: bool, brief: &str, by: &str) -> Value {
        json!({"auto": {"on": auto, "aim": "good"}, "brief": brief, "briefBy": by})
    }
    #[test]
    fn a_brief_of_a_person_is_never_the_architects() {
        assert!(its_own(&rec(true, "", "")) && its_own(&rec(true, " \n", "")) && its_own(&rec(true, "A pond", "architect")));
        assert!(!its_own(&rec(true, "A pond", "")) && !its_own(&rec(true, "A pond", "owner")) && !its_own(&rec(false, "", "")) && !its_own(&rec(false, "A pond", "architect")));
        assert!(told(&rec(false, "", "")).is_empty() && told(&rec(true, "A pond", "owner")).is_empty());
        assert!(told(&rec(true, "", "")).contains("Before team_plan") && told(&rec(true, "A pond", "architect")).contains("yours to keep"));
    }
    #[test]
    fn steps_come_as_models_write_them() {
        let want = vec!["Open index.html".to_string(), "Press Start".into(), "3 frogs appear".into()];
        assert_eq!(steps(&json!(["1. Open index.html", "- Press Start", "3 frogs appear", " "])), want);
        assert_eq!(steps(&json!("[\"Open index.html\", \"Press Start\", \"3 frogs appear\"]")), want);
        assert_eq!(steps(&json!("1) Open index.html\n2) Press Start\n3 frogs appear")), want);
        assert!(steps(&Value::Null).is_empty() && steps(&json!(vec!["x"; 40])).len() == MAX_STEPS);
    }
    #[test]
    fn the_chat_shows_what_was_taken_and_nothing_else() {
        let a = json!({"text": "# A pond\n\n**What it is:**\n- Frogs jump\n* It is **calm** (my choice)", "try": ["Open index.html"]});
        let k = kept("mcp__vabrik__propose_brief", &a, "Taken: the first brief of this project.").unwrap();
        assert_eq!((k.0, k.1, k.2), (true, vec![("A pond".to_string(), true), ("What it is:".into(), true), ("Frogs jump".into(), false), ("It is calm (my choice)".into(), false)], vec!["Open index.html".to_string()]));
        assert!(kept("propose_brief", &a, "Proposed as bp-1.").is_none() && kept("board_add", &a, "Taken: the first").is_none());
    }
}
