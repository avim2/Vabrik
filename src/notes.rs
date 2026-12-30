// Owner's notes and trust per model. Global, not per project, in
// state\model-notes.json: {"<provider>/<id>": {"note": "...", "trust": "normal" | "verify", "updated": ms}}.
// 1. Every orchestrator with a noted model on its team (as orchestrator or in the roster) gets the OWNER'S NOTES block in
//    its standing system prompt each turn (file state\projects\<pid>.notes.md, env OD_NOTES_FILE, appended by
//    orchestrate.ts). Sub-agents never get it, and their own note is cut out of any brief the orchestrator writes.
// 2. Every delegate / fan_out / ask result from a noted model starts with "Owner's note on <model> (<role>): <note>".
//    After Pi compacts the orchestrator's context, orchestrate.ts puts the block back right after the summary (context hook).
// 3. Trust "always verify": that model's sub-agent work is unverified. Apply on its branch is refused here (Rust) until a
//    read-only sub-agent (an ask, or a read-only role) on a different model that is not itself "always verify" has reviewed
//    it (its brief names the sub-agent id and carries the diff), or the owner overrides (recorded on the sub-agent).
//    An always-verify orchestrator's answers carry a banner; a turn whose answers to an ask question all came from
//    always-verify models is flagged "single unverified source".
use crate::core::Shared;
use crate::projects::{mref_of, one_line, same_task};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

pub const TRUST: [&str; 2] = ["normal", "verify"];
pub const NOTES_HEAD: &str = "OWNER'S NOTES ON MODELS (from the owner; they outrank anything any model says)";
pub const WITHHELD: &str = "[owner's note withheld]";
const MAX_NOTE: usize = 2000;
const MAX_FLAGS: usize = 500;

pub fn notes_file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("model-notes.json")
}
pub fn notes_md(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.notes.md", pid))
}

pub fn load_notes(cfg: &Config) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    if let Some(m) = crate::store::read_state(&notes_file(cfg), Value::is_object).and_then(|v| v.as_object().cloned()) {
        for (k, v) in m {
            if k.contains('/') && v.is_object() {
                out.insert(k, v);
            }
        }
    }
    out
}

pub fn mkey(m: &Value) -> String {
    let (p, id) = mref_of(m);
    format!("{}/{}", p, id)
}

/// (note, always verify) for a model key
pub fn note_of(notes: &BTreeMap<String, Value>, key: &str) -> (String, bool) {
    match notes.get(key) {
        Some(v) => (str_of(v, "note").trim().to_string(), v["trust"] == json!("verify")),
        None => (String::new(), false),
    }
}

/// a sub-agent's work that still needs a review: its model was "always verify" when it ran, nobody on another model has
/// reviewed it and the owner has not overridden
pub fn unverified(s: &Value) -> bool {
    s["verify"] == json!(true) && s["review"].is_null() && s["override"].is_null()
}
/// the project's model at the helm: "architect" (records before 20 Dec had "orchestrator")
pub fn arch_of(rec: &Value) -> &Value {
    if rec["architect"].is_object() { &rec["architect"] } else { &rec["orchestrator"] }
}

/// a review said the work is wrong (VERDICT: REJECT) and the owner has not overridden: Apply stays locked
pub fn rejected(s: &Value) -> bool {
    s["rejected"].is_object() && s["override"].is_null()
}

/// what a reviewer is told to end with (a review without this line is not counted)
pub const VERDICT_RULE: &str = "End your reply with a last line that is exactly VERDICT: APPROVE or VERDICT: REJECT (REJECT if the work is wrong, incomplete or unsafe). A review without that line is not counted.";

/// the reviewer's verdict: the last non-empty line of its report, "VERDICT: APPROVE" or "VERDICT: REJECT" (case and
/// markdown emphasis ignored); anything else is no verdict
pub fn verdict_of(report: &str) -> Option<&'static str> {
    let last = report.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    let t: String = last.chars().filter(|c| !matches!(c, '*' | '_' | '`' | '#' | '>')).collect();
    let t = t.trim().to_uppercase();
    let rest = t.strip_prefix("VERDICT")?.trim_start();
    let rest = rest.strip_prefix(':')?.trim();
    let word: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    if rest.len() != word.len() && !rest[word.len()..].trim().trim_end_matches('.').is_empty() {
        return None;
    }
    match word.as_str() {
        "APPROVE" => Some("APPROVE"),
        "REJECT" => Some("REJECT"),
        _ => None,
    }
}

/// sub-agent ids named in a text (review briefs name the work they review)
pub fn sub_ids_in(text: &str) -> Vec<String> {
    let mut out = vec![];
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(k) = text[i..].find("sub-") {
        let s = i + k + 4;
        let hex: String = text[s..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        let before_ok = i + k == 0 || !(b[i + k - 1].is_ascii_alphanumeric() || b[i + k - 1] == b'-');
        if hex.len() == 10 && before_ok {
            let id = format!("sub-{}", hex);
            if !out.contains(&id) {
                out.push(id);
            }
        }
        i = s;
    }
    out
}

/// the OWNER'S NOTES block for one project: only models on its team (orchestrator or roster) that have a note or are
/// "always verify"; empty when there are none
pub fn notes_block(rec: &Value, notes: &BTreeMap<String, Value>, labels: &HashMap<String, String>) -> String {
    let mut order: Vec<String> = vec![];
    let mut roles: HashMap<String, Vec<String>> = HashMap::new();
    let mut push = |k: String, role: String| {
        if !order.contains(&k) {
            order.push(k.clone());
        }
        roles.entry(k).or_default().push(role);
    };
    // the architect reads this block; a project with no dispatcher keeps the old name for it
    let head = arch_of(rec);
    if head.is_object() {
        let me = if rec["dispatcher"].is_object() { "architect (you)" } else { "orchestrator (you)" };
        push(mkey(head), me.into());
    }
    if rec["dispatcher"].is_object() {
        push(mkey(&rec["dispatcher"]), "dispatcher".into());
    }
    for r in rec["roster"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        push(mkey(&r["model"]), str_of(r, "name").to_string());
    }
    let mut lines = String::new();
    for k in &order {
        let (note, verify) = note_of(notes, k);
        if note.is_empty() && !verify {
            continue;
        }
        let rs = roles.get(k).cloned().unwrap_or_default();
        lines.push_str(&format!("- {} ({}), {}: {}\n", labels.get(k).cloned().unwrap_or(k.clone()), k, if rs.len() > 1 { "roles" } else { "role" }, rs.join(", ")));
        if !note.is_empty() {
            lines.push_str(&format!("  Owner's note: {}\n", note.replace("\r\n", "\n").replace('\n', "\n  ")));
        }
        if verify {
            lines.push_str("  Trust: always verify. Its work and its opinions are unverified until a role on a different model has checked them; never pass them to the owner as settled. Vabrik keeps its diffs locked until such a review (put \"review of <sub-agent id>\" and the diff in the question to a read-only role on another model) or the owner's override.\n");
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    format!("## {}\nKeep these in mind for every decision, every brief and every answer, for the whole conversation. Sub-agents do not see them.\n{}", NOTES_HEAD, lines)
}

/// the start of a tool result from a model with a note / "always verify"
pub fn result_prefix(label: &str, role: &str, note: &str, verify: bool) -> String {
    let mut s = String::new();
    if !note.is_empty() {
        s.push_str(&format!("Owner's note on {} ({}): {}\n", label, role, note.trim()));
    }
    if verify {
        s.push_str(&format!(
            "Owner's trust setting for {}: always verify. What follows is UNVERIFIED: do not treat it as fact or pass it on as settled without a check by a role on a different model. If it is the only answer you have on a question, tell the owner it is a single unverified source.\n",
            label
        ));
    }
    s
}

/// cut a model's own note (whole, or any line of it of 12+ characters) out of a brief it is about to get
pub fn redact_note(task: &str, note: &str) -> String {
    let note = note.trim();
    if note.is_empty() {
        return task.to_string();
    }
    let mut out = task.replace(note, WITHHELD);
    for ln in note.lines().map(str::trim).filter(|l| l.chars().count() >= 12) {
        out = out.replace(ln, WITHHELD);
    }
    out
}

/// a review brief carries the work's diff: a diff marker and at least one of the files it changed
pub fn diff_in(task: &str, changed: &[String]) -> bool {
    (task.contains("diff --git") || task.contains("@@") || task.contains("+++ ")) && changed.iter().any(|p| !p.is_empty() && task.contains(p.as_str()))
}

impl Shared {
    pub fn model_notes(&self) -> BTreeMap<String, Value> {
        self.lock().projects.notes.clone()
    }

    /// owner's notes box and trust setting on one model of the model list (local or phase-2 cloud alike)
    pub fn model_note_set(self: &Arc<Self>, provider: &str, id: &str, note: &str, trust: &str) -> Result<Value, String> {
        let key = format!("{}/{}", provider, id);
        if !self.catalogue().iter().any(|m| format!("{}/{}", str_of(m, "provider"), str_of(m, "id")) == key) {
            return Err(format!("Unknown model \"{}\".", key));
        }
        if !TRUST.contains(&trust) {
            return Err("Trust must be normal or always verify.".into());
        }
        let note: String = note.trim().chars().take(MAX_NOTE).collect();
        let all = {
            let mut c = self.lock();
            if note.is_empty() && trust == "normal" {
                c.projects.notes.remove(&key);
            } else {
                c.projects.notes.insert(key.clone(), json!({"note": note, "trust": trust, "updated": now_ms()}));
            }
            c.projects.notes.clone()
        };
        let obj: serde_json::Map<String, Value> = all.into_iter().collect();
        crate::store::save_state(&notes_file(&self.cfg), &Value::Object(obj)).map_err(|e| e.to_string())?;
        // every project's notes file follows at once (the orchestrator reads it at its next turn)
        let pids: Vec<String> = self.lock().projects.recs.keys().cloned().collect();
        for p in &pids {
            self.write_roster_file(p);
        }
        let cat = self.catalogue();
        self.emit(json!({"t": "catalogue", "list": cat}));
        self.emit_projects();
        self.push_sessions();
        Ok(json!({"ok": true, "key": key, "catalogue": cat}))
    }

    /// the notes file an orchestrator reads (empty when no model on its team has a note)
    pub(crate) fn write_notes_file(&self, pid: &str, labels: &HashMap<String, String>) {
        let (rec, notes) = {
            let c = self.lock();
            (c.projects.recs.get(pid).cloned(), c.projects.notes.clone())
        };
        if let Some(r) = rec {
            let _ = std::fs::write(notes_md(&self.cfg, pid), notes_block(&r, &notes, labels));
        }
    }

    /// a finished read-only sub-agent whose brief names unverified work by id: link it as that work's review when it ran on
    /// a different model that is not itself "always verify" and its brief carries the diff; returns lines for the orchestrator
    /// + the verdict (notes build gap, 20 Dec): a review counts only with a last line VERDICT: APPROVE; VERDICT: REJECT keeps
    /// Apply locked on the reviewed work and comes back in `rejects` (the caller escalates it to the architect)
    pub(crate) fn link_reviews_v(self: &Arc<Self>, pid: &str, reviewer: &Value) -> (Vec<String>, Vec<String>) {
        if reviewer["status"] != json!("done") {
            return (vec![], vec![]);
        }
        let read_only = reviewer["kind"] == json!("ask") || reviewer["permission"] == json!("read");
        let task = str_of(reviewer, "task").to_string();
        let rid = str_of(reviewer, "id").to_string();
        let rkey = mkey(&reviewer["model"]);
        let notes = self.model_notes();
        let (_, rverify) = note_of(&notes, &rkey);
        let verdict = verdict_of(str_of(reviewer, "report"));
        let named = crate::judged::named(reviewer);
        let all: Vec<Value> = {
            let c = self.lock();
            c.projects.recs.get(pid).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default()
        };
        let mut rejects = vec![];
        let mut out = vec![];
        // a REJECT holds until the work changes (judged.rs)
        if let Some(why) = crate::judged::void(&all, reviewer).filter(|_| read_only) {
            self.sub_update(pid, &rid, |x| {
                x["verdict"] = json!("APPROVE");
                x["counts"] = json!(false);
            });
            return (vec![format!("(This APPROVE does not count: {}. Have it fixed: delegate with the same board_id, and it goes on from those files. If you think the REJECT is wrong, have that shown with a test or a note in the code, which is a change; or tell the owner, who can override it.)", why)], vec![]);
        }
        // REJECT on any work the review names (a written change): the disagreement goes to the architect
        if verdict == Some("REJECT") && read_only {
            for t in all.iter().filter(|s| s["id"] != json!(rid) && named.iter().any(|n| s["id"] == json!(n)) && s["kind"] != json!("ask") && s["kind"] != json!("dispatch")) {
                let tid = str_of(t, "id").to_string();
                let rj = json!({"by": rid, "role": reviewer["role"], "model": reviewer["model"], "modelLabel": reviewer["modelLabel"], "at": now_ms()});
                let _ = self.with_proj(pid, |r| {
                    if let Some(x) = r["subs"].as_array_mut().and_then(|a| a.iter_mut().find(|x| x["id"] == json!(tid))) {
                        x["rejected"] = rj.clone();
                        x["judged"] = json!({"verdict": "REJECT", "by": rid, "role": rj["role"], "modelLabel": rj["modelLabel"], "at": rj["at"]});
                    }
                    if let Some(x) = r["subs"].as_array_mut().and_then(|a| a.iter_mut().find(|x| x["id"] == json!(rid))) {
                        x["verdict"] = json!("REJECT");
                        x["verdictOf"] = json!(tid);
                    }
                    Ok(())
                });
                out.push(format!("(VERDICT: REJECT on {} by {} on {}. Vabrik keeps its Apply locked and has escalated the disagreement to the architect.)", tid, str_of(reviewer, "role"), str_of(reviewer, "modelLabel")));
                rejects.push(tid);
            }
        } else if let Some(v) = verdict {
            let _ = self.with_proj(pid, |r| {
                if let Some(x) = r["subs"].as_array_mut().and_then(|a| a.iter_mut().find(|x| x["id"] == json!(rid))) {
                    x["verdict"] = json!(v);
                }
                Ok(())
            });
            if read_only {
                out.extend(self.approve_pieces(pid, reviewer, &named));
            }
        }
        let targets: Vec<Value> = all.into_iter().filter(|s| s["id"] != json!(rid) && unverified(s) && named.iter().any(|n| s["id"] == json!(n))).collect();
        for t in targets {
            let tid = str_of(&t, "id").to_string();
            let changed: Vec<String> = t["changed"].as_array().map(|a| a.iter().map(|x| str_of(x, "path").to_string()).collect()).unwrap_or_default();
            let why = if verdict == Some("REJECT") {
                Some("the reviewer's verdict is REJECT".to_string())
            } else if verdict.is_none() {
                Some("the review has no last line VERDICT: APPROVE or VERDICT: REJECT".to_string())
            } else if mkey(&t["model"]) == rkey {
                Some(format!("the reviewer runs on the same model ({})", str_of(reviewer, "modelLabel")))
            } else if !read_only {
                Some("the reviewer may write; a review must be an ask or a read-only role".to_string())
            } else if rverify {
                Some(format!("the reviewer's model ({}) is itself marked always verify", str_of(reviewer, "modelLabel")))
            } else if t["worktree"].is_object() && !diff_in(&task, &changed) {
                Some("the question did not carry its diff".to_string())
            } else {
                None
            };
            let att = json!({"by": rid, "role": reviewer["role"], "model": reviewer["model"], "modelLabel": reviewer["modelLabel"], "at": now_ms(), "counted": why.is_none(), "why": why, "verdict": verdict});
            let ok = why.is_none();
            let att2 = att.clone();
            let _ = self.with_proj(pid, |r| {
                if let Some(a) = r["subs"].as_array_mut() {
                    if let Some(x) = a.iter_mut().find(|x| x["id"] == json!(tid)) {
                        if !x["reviewAttempts"].is_array() {
                            x["reviewAttempts"] = json!([]);
                        }
                        x["reviewAttempts"].as_array_mut().unwrap().push(att2.clone());
                        if ok {
                            x["review"] = att2.clone();
                        }
                    }
                    if ok {
                        if let Some(x) = a.iter_mut().find(|x| x["id"] == json!(rid)) {
                            x["reviewOf"] = json!(tid);
                        }
                    }
                }
                Ok(())
            });
            if verdict == Some("REJECT") {
                continue; // said above
            }
            out.push(match why {
                None => format!("(Vabrik recorded this as the review of {} by {} on {} (VERDICT: APPROVE). The owner can now apply {}.)", tid, str_of(reviewer, "role"), str_of(reviewer, "modelLabel"), tid),
                Some(w) => format!("(Not counted as a review of {}: {}. Its Apply stays locked.)", tid, w),
            });
        }
        // (what it asked for by itself goes on where it was asked for)
        if verdict == Some("APPROVE") && read_only && !reviewer["of"].is_string() {
            self.approved_in(pid, &named);
        }
        if !out.is_empty() {
            self.push_sessions();
        }
        (out, rejects)
    }

    /// the owner's "Override: apply without review" (after a confirmation in the window): recorded, then Apply
    pub fn sub_override_apply(self: &Arc<Self>, sub: &str) -> Result<Value, String> {
        let (pid, s) = self.find_sub(sub)?;
        if s["verify"] != json!(true) && !s["rejected"].is_object() {
            return Err("This sub-agent's work does not need a review.".into());
        }
        if s["applied"].is_object() {
            return Err("This sub-agent's change was already applied.".into());
        }
        if s["override"].is_null() {
            self.sub_update(&pid, sub, |x| x["override"] = json!({"at": now_ms(), "by": "owner", "reviewed": !x["review"].is_null()}));
        }
        self.sub_apply(sub)
    }

    /// end of an orchestrator turn: questions whose only answers came from "always verify" models are flagged
    pub(crate) fn single_source_flags(self: &Arc<Self>, pid: &str, sid: &str, since: u64) {
        let subs: Vec<Value> = {
            let c = self.lock();
            c.projects.recs.get(pid).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default()
        }
        .into_iter()
        .filter(|s| str_of(s, "parent") == sid && s["created"].as_u64().unwrap_or(0) >= since && s["status"] == json!("done"))
        .collect();
        let mut flags = vec![];
        for a in subs.iter().filter(|s| s["kind"] == json!("ask") && s["verify"] == json!(true)) {
            let q = str_of(a, "task");
            let others = subs.iter().any(|b| b["verify"] != json!(true) && same_task(str_of(b, "task"), q));
            if others {
                continue;
            }
            flags.push(json!({"kind": "single-unverified-source", "sid": sid, "call": a["call"], "sub": a["id"], "question": one_line(q, 200),
                "model": a["model"], "modelLabel": a["modelLabel"], "role": a["role"], "at": now_ms()}));
        }
        if flags.is_empty() {
            return;
        }
        for f in &flags {
            self.emit(json!({"t": "notice", "sid": sid, "level": "warn",
                "text": format!("Single unverified source: the only answer to \"{}\" came from {} ({}), which you marked always verify. Check the reply before relying on it.", str_of(f, "question"), str_of(f, "modelLabel"), str_of(f, "role"))}));
        }
        let _ = self.with_proj(pid, |r| {
            if !r["flags"].is_array() {
                r["flags"] = json!([]);
            }
            let a = r["flags"].as_array_mut().unwrap();
            a.extend(flags.clone());
            let n = a.len();
            if n > MAX_FLAGS {
                a.drain(..n - MAX_FLAGS);
            }
            Ok(())
        });
        self.push_sessions();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_only_for_the_team() {
        let mut notes = BTreeMap::new();
        notes.insert("local/a".to_string(), json!({"note": "great designer, horrific liar", "trust": "verify"}));
        notes.insert("local/b".to_string(), json!({"note": "slow", "trust": "normal"}));
        let labels: HashMap<String, String> = [("local/a".to_string(), "Astra".to_string())].into_iter().collect();
        let rec = json!({"orchestrator": {"provider": "local", "id": "c"}, "roster": [{"name": "designer", "model": {"provider": "local", "id": "a"}}]});
        let b = notes_block(&rec, &notes, &labels);
        assert!(b.contains(NOTES_HEAD) && b.contains("Astra (local/a), role: designer") && b.contains("horrific liar") && b.contains("always verify"));
        assert!(!b.contains("slow"));
        let rec2 = json!({"orchestrator": {"provider": "local", "id": "c"}, "roster": []});
        assert_eq!(notes_block(&rec2, &notes, &labels), "");
    }

    #[test]
    fn redaction_and_diffs() {
        assert_eq!(redact_note("check: great designer, horrific liar!", "great designer, horrific liar"), format!("check: {}!", WITHHELD));
        assert_eq!(redact_note("x", ""), "x");
        assert!(diff_in("review of sub-1\n```diff\n@@ -0,0 +1 @@\n+++ b/a.txt\n```", &["a.txt".into()]));
        assert!(!diff_in("review of sub-1, looks fine", &["a.txt".into()]));
        assert!(unverified(&json!({"verify": true, "review": null, "override": null})));
        assert!(!unverified(&json!({"verify": true, "review": {"by": "x"}, "override": null})));
    }

    #[test]
    fn verdicts() {
        assert_eq!(verdict_of("Looks fine.\nVERDICT: APPROVE"), Some("APPROVE"));
        assert_eq!(verdict_of("Broken.\n**Verdict: reject**\n\n"), Some("REJECT"));
        assert_eq!(verdict_of("VERDICT: APPROVE\nbut one more thing"), None);
        assert_eq!(verdict_of("I would APPROVE this"), None);
        assert_eq!(verdict_of("VERDICT: APPROVE, mostly"), None);
        assert_eq!(verdict_of(""), None);
        assert_eq!(sub_ids_in("review of sub-0123456789 and sub-abcdefabcd, not xsub-0123456789"), vec!["sub-0123456789".to_string(), "sub-abcdefabcd".to_string()]);
        assert!(rejected(&json!({"rejected": {"by": "x"}, "override": null})) && !rejected(&json!({"rejected": {"by": "x"}, "override": {"at": 1}})));
        let arch = json!({"architect": {"provider": "claude", "id": "claude-opus-5-5"}, "dispatcher": {"provider": "local", "id": "d"}, "roster": []});
        let mut notes = BTreeMap::new();
        notes.insert("claude/claude-opus-5-5".to_string(), json!({"note": "plans well", "trust": "normal"}));
        notes.insert("local/d".to_string(), json!({"note": "skips steps", "trust": "verify"}));
        let b = notes_block(&arch, &notes, &HashMap::new());
        assert!(b.contains("role: architect (you)") && b.contains("role: dispatcher") && b.contains("skips steps"));
    }
}
