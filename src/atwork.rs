// Which models run right now, over all projects and chats, and what the owner has not seen yet: a question at the end of a
// reply, a finished reply, a turn that failed. It is always in sight which models are
// running, and when one "has a question/finished response/permission check".) The rows of the session list carry both
// (core.rs list_sessions_locked): "run" while a model works or waits, "unread" after a turn the owner has not looked at.
// Only chats have unread marks: what a sub-agent finishes goes to its architect, whose next reply gets one.
use crate::core::{Core, Live, LiveKind, Shared};
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::sync::Arc;

/// what a turn leaves behind. The end of the model's last text decides whether it asks something
pub fn ending(error: bool, text: &str) -> &'static str {
    if error {
        "failed"
    } else if question(text).is_some() {
        "question"
    } else {
        "done"
    }
}
/// the question a reply ends with: its last line, if that asks something
pub fn question(text: &str) -> Option<String> {
    let last = text.lines().rev().map(|l| l.trim()).find(|l| !l.is_empty() && !l.chars().all(|c| matches!(c, '`' | '-' | '*' | '_' | '=')))?;
    let bare = last.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '_' | '"' | '\'' | ')' | '`' | '\u{201d}' | '\u{2019}'));
    if !bare.ends_with(['?', '\u{ff1f}']) {
        return None;
    }
    let clean: String = last.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '#' | '*' | '-' | '>' | '_')).chars().filter(|c| !matches!(c, '*' | '`')).collect();
    // the question itself, when the line says more before it
    let from = clean.trim_end_matches(|c: char| c != '?' && c != '\u{ff1f}').char_indices().rev().skip(1).scan(' ', |after, (i, c)| {
        let hit = matches!(c, '.' | '!' | '?' | ':') && after.is_whitespace();
        *after = c;
        Some((i + c.len_utf8(), hit))
    });
    let start = from.into_iter().find(|x| x.1).map(|x| x.0).unwrap_or(0);
    let q = clean[start..].trim();
    let q = if q.chars().count() < 12 { clean.trim() } else { q };
    Some(one_line(q, 160))
}

/// a chat's turn is over: remember that the owner has not seen it. `halt` = what ended a team's work before it was done (halts.rs).
/// Returns what happened, for the notice outside the window
pub fn turn_over(c: &mut Core, lid: u64, aborted: bool, halt: Option<&str>) -> Option<Value> {
    let l = c.lives.get(&lid)?;
    let id = l.id.clone().filter(|_| !l.kind.is_worker() && !aborted && !l.asked)?;
    // (a research answer ends with quotes from pages: a question mark there asks the owner nothing)
    let kind = if l.kind == LiveKind::Research && l.error.is_none() { "done" } else { ending(l.error.is_some() || halt.is_some(), &l.last_text) };
    let mut u = json!({"kind": kind, "at": now_ms()});
    match kind {
        "question" => u["text"] = json!(question(&l.last_text)),
        "failed" => (u["text"], u["early"]) = (json!(halt.or(l.error.as_deref()).map(|e| one_line(e, 160))), json!(halt.is_some())),
        _ => {}
    }
    let label = l.label.clone();
    c.index["unread"][&id] = u.clone();
    Some(json!({"t": "turn_over", "sid": id, "kind": kind, "label": label, "early": halt.is_some()}))
}
/// the same for a chain (chain.rs): it ended, or its plan failed
pub fn chain_over(c: &mut Core, id: &str, state: &str, error: Option<&str>) -> Option<Value> {
    let kind = match state {
        "done" => "done",
        "failed" | "plan_failed" | "plan_unclean" => "failed",
        _ => {
            if let Some(m) = c.index["unread"].as_object_mut() {
                m.remove(id);
            }
            return None;
        }
    };
    c.index["unread"][id] = json!({"kind": kind, "at": now_ms(), "text": error.map(|e| one_line(e, 160))});
    Some(json!({"t": "turn_over", "sid": id, "kind": kind, "label": ""}))
}
/// what one live child does, for the overview; None when it is idle
pub fn run_of(l: &Live) -> Option<Value> {
    if !l.streaming && l.pending.is_empty() {
        return None;
    }
    let state = if !l.pending.is_empty() {
        "waiting"
    } else if !l.odtool.is_empty() && !l.looking && matches!(l.kind, LiveKind::Orch { .. } | LiveKind::Disp { .. }) {
        "team"
    } else {
        "working"
    };
    Some(json!({"label": l.label, "provider": l.card_id.as_deref().map(provider_of), "since": l.turn_at, "state": state}))
}
fn provider_of(card: &str) -> &str {
    match card.split_once(':') {
        Some((p, _)) if p == "node" || crate::projects::is_cloud_provider(p) => p,
        _ => "local",
    }
}

impl Shared {
    /// the owner has this chat in front of them: its mark goes. A question stays noted, quietly, until the chat goes on
    pub fn session_seen(self: &Arc<Self>, id: &str) {
        let mut c = self.lock();
        let u = c.index["unread"][id].clone();
        if !u.is_object() || u["seen"] == json!(true) {
            return;
        }
        if u["kind"] == json!("question") {
            c.index["unread"][id]["seen"] = json!(true);
        } else if let Some(m) = c.index["unread"].as_object_mut() {
            m.remove(id);
        }
        self.save_index(&c);
        drop(c);
        self.push_sessions();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_reply_that_ends_with_a_question_asks_the_owner() {
        assert_eq!(question("Done.\n\nShall I also update the docs?"), Some("Shall I also update the docs?".into()));
        assert_eq!(question("I changed three files. Do you want me to push them?\n"), Some("Do you want me to push them?".into()));
        assert_eq!(question("**Which one do you prefer, A or B?**\n\n---\n"), Some("Which one do you prefer, A or B?".into()));
        // a short question keeps what stands before it, which says what it is about
        assert_eq!(question("- The port is 47610. Is it?"), Some("The port is 47610. Is it?".into()));
        assert_eq!(question("Version 2.0.1 or 2.1?"), Some("Version 2.0.1 or 2.1?".into()));
        assert_eq!(question("Why does it fail? Because the port is taken."), None);
        assert_eq!(question(""), None);
        assert_eq!(question("```\n"), None);
    }
    #[test]
    fn a_turn_ends_failed_asking_or_done() {
        assert_eq!((ending(true, "ok?"), ending(false, "ok, go on with it?"), ending(false, "All done.")), ("failed", "question", "done"));
    }
}
