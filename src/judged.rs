// Every piece of code is judged before it goes into the folder. In the owner's first long run (29 Dec 2026) the judge of the team was asked
// once, at the end, about ten pieces together; the fix after its last verdict was looked at by nobody, and the same judge first
// rejected a piece and approved it six minutes later, with nothing changed. So this is no longer left to the architect:
//   by itself     a finished piece with code in it goes to the team's judge, in a copy of its own that is thrown away afterwards; it may run
//                 the tests there. Approved: it goes on to the merge queue. Rejected: it stays out, and the architect gets the whole report
//   goes on       the next try of that task begins with the rejected files, not from the start
//   stands        an APPROVE on work that was rejected and has not changed since does not count
//   last change   a task whose last change nobody judged is signed off only with a reason, which the owner sees
// Off: a project without a judge, or one whose owner switched it off (`judging`). A judge is a role that may only read and whose name says
// that it judges (keeps.rs).
use crate::chain::git;
use crate::core::Shared;
use crate::keeps::judges;
use crate::notes::{mkey, verdict_of, VERDICT_RULE};
use crate::projects::SubSpec;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// letters of a brief that go to the judge: the change itself, what was asked, what the worker says, and an earlier rejection
const DIFF: usize = 24_000;
const ASKED: usize = 6_000;
const SAID: usize = 6_000;
const BEFORE: usize = 6_000;
/// letters of a review that go to the architect at once
pub const REVIEW: usize = 12_000;

/// a long text with its beginning and its end: what a review comes to stands at its end
pub fn whole(t: &str, most: usize) -> String {
    let t = t.trim();
    let n = t.chars().count();
    if n <= most {
        return t.to_string();
    }
    let (a, b) = (most * 2 / 3, most / 3);
    let head: String = t.chars().take(a).collect();
    let tail: String = t.chars().skip(n - b).collect();
    format!("{}\n(... {} letters left out here ...)\n{}", head.trim_end(), n - a - b, tail.trim_start())
}

/// is it on for this project? As long as its owner did not switch it off
pub fn on(rec: &Value) -> bool {
    rec["judging"] != json!("off")
}
/// may this role run commands in the copy it judges in? As the owner set it; a judge may
pub fn tries(role: &Value) -> bool {
    can_try(role) && role["tries"] != json!(false)
}
pub fn can_try(role: &Value) -> bool {
    // (and whoever tries out something that is started first: played.rs)
    (judges(str_of(role, "name")) || role["visits"] == json!(true)) && !matches!(str_of(role, "permission"), "write" | "run") && role["model"]["provider"] != json!("node")
}
/// the role that judges the work of this model: one on another model where there is one
pub fn judge_of<'a>(rec: &'a Value, model: &Value) -> Option<&'a Value> {
    let l: Vec<&Value> = rec["roster"].as_array()?.iter().filter(|r| can_try(r)).collect();
    l.iter().find(|r| mkey(&r["model"]) != mkey(model)).or(l.first()).copied()
}
const CODE: [&str; 62] = [
    "rs", "py", "js", "mjs", "cjs", "ts", "tsx", "jsx", "vue", "svelte", "html", "htm", "css", "scss", "less", "c", "h", "cc", "cpp", "cxx", "hpp", "cs", "fs", "vb", "java", "kt", "kts", "scala", "go", "rb", "php", "pl", "lua", "swift", "m", "mm",
    "dart", "ex", "exs", "erl", "hs", "ml", "clj", "r", "jl", "sh", "bash", "ps1", "psm1", "bat", "cmd", "sql", "gd", "gdshader", "glsl", "hlsl", "wgsl", "shader", "zig", "nim", "asm", "s",
];
pub fn is_code(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    name.rsplit_once('.').is_some_and(|(_, e)| CODE.contains(&e.to_lowercase().as_str()))
}
fn paths(s: &Value) -> Vec<&str> {
    s["changed"].as_array().into_iter().flatten().map(|x| str_of(x, "path")).collect()
}
/// tests, and what they are measured against
fn is_test(path: &str) -> bool {
    path.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "test" | "tests" | "testing" | "spec" | "specs" | "smoke" | "e2e" | "fixture" | "fixtures" | "snapshot" | "snapshots" | "golden" | "expected"))
}
/// a finished piece of a worker that changed files
fn made(s: &Value) -> bool {
    s["status"] == json!("done") && !s["lost"].is_object() && matches!(str_of(s, "kind"), "delegate" | "fan_out") && !judges(str_of(s, "role")) && !paths(s).is_empty()
}
/// one that was stopped, or came to no end, and had changed files by then: they are on its branch
pub fn half(s: &Value) -> bool {
    matches!(str_of(s, "status"), "failed" | "stopped") && !s["lost"].is_object() && s["worktree"].is_object() && s["worktree"]["discarded"] != json!(true) && matches!(str_of(s, "kind"), "delegate" | "fan_out") && !judges(str_of(s, "role")) && !paths(s).is_empty()
}
/// ... and code: what this is about
fn piece(s: &Value) -> bool {
    made(s) && paths(s).into_iter().any(is_code)
}
/// does somebody judge this piece in this project?
pub fn wants(rec: &Value, s: &Value) -> bool {
    on(rec) && piece(s) && judge_of(rec, &s["model"]).is_some()
}
fn approved(s: &Value) -> bool {
    !crate::notes::rejected(s) && (s["judged"]["verdict"] == json!("APPROVE") || s["review"].is_object() || s["override"].is_object())
}
/// what a review is about: the piece Vabrik sent it, else every one its question names
pub fn named(reviewer: &Value) -> Vec<String> {
    match reviewer["of"].as_str() {
        Some(o) => vec![o.to_string()],
        None => crate::notes::sub_ids_in(str_of(reviewer, "task")),
    }
}
/// why a piece does not go into the folder by itself yet
pub fn waits(rec: &Value, s: &Value) -> Option<String> {
    if s["off"].is_object() {
        return Some(crate::stopwork::says(s));
    }
    (wants(rec, s) && !approved(s)).then(|| match str_of(&s["judged"], "why") {
        _ if crate::tested::red(s) => "its tests fail".to_string(),
        "" => "nobody has judged it yet".to_string(),
        w => format!("the judge came to no verdict: {}", w),
    })
}
/// why a task is signed off only with a reason: what was done last for it was judged by nobody, or rejected
pub fn missing(rec: &Value, tid: &str) -> Option<String> {
    let s = rec["subs"].as_array()?.iter().rev().find(|s| s["board"] == json!(tid) && piece(s) && s["worktree"]["discarded"] != json!(true))?;
    if !wants(rec, s) || approved(s) {
        return None;
    }
    let id = str_of(s, "id");
    Some(if crate::notes::rejected(s) || s["judged"]["verdict"] == json!("REJECT") { format!("its last change ({}) was rejected", id) } else { format!("nobody has judged its last change ({})", id) })
}
fn bad(s: &Value) -> bool {
    crate::notes::rejected(s) || crate::tested::red(s)
}
/// The piece that the next one for a task goes on from: a rejected one, whoever did it, and a good or an unfinished one of the same role that is not in the
/// project's folder yet (without it that role would stand before a folder in which its own work is missing). Good work that the merge queue
/// sent back does not fit the folder as it is now: that task begins with the folder's newer state (projects.rs run_sub_inner)
pub fn goes_on<'a>(rec: &'a Value, tid: &str, role: &str) -> Option<&'a Value> {
    let s = rec["subs"].as_array()?.iter().rev().find(|s| s["board"] == json!(tid) && (made(s) || half(s)))?;
    let back = || rec["queue"]["items"].as_array().is_some_and(|l| l.iter().any(|i| i["sub"] == s["id"] && i["state"] == json!("bounced")));
    ((bad(s) || (s["role"] == json!(role) && !back())) && s["worktree"].is_object() && s["worktree"]["discarded"] != json!(true) && !s["applied"].is_object()).then_some(s)
}
/// Why an APPROVE does not count: somebody rejected this very work, and nothing of it changed since. A change is a piece that was finished
/// later and goes on from it, belongs to the same task, or is named with it (in its own brief or in this review's)
pub fn void(subs: &[Value], reviewer: &Value) -> Option<String> {
    if verdict_of(str_of(reviewer, "report")) != Some("APPROVE") {
        return None;
    }
    let named = named(reviewer);
    let rid = str_of(reviewer, "id");
    subs.iter().filter(|s| named.iter().any(|n| n == str_of(s, "id")) && crate::notes::rejected(s) && str_of(&s["rejected"], "by") != rid).find_map(|s| {
        let (id, at) = (str_of(s, "id"), s["rejected"]["at"].as_u64().unwrap_or(0));
        let by = str_of(&s["rejected"], "by");
        let newer = subs.iter().any(|x| {
            x["status"] == json!("done") && str_of(x, "id") != id && !paths(x).is_empty() && x["ended"].as_u64().unwrap_or(0) > at && {
                let task = str_of(x, "task");
                x["after"] == json!(id) || (s["board"].is_string() && x["board"] == s["board"]) || task.contains(id) || (!by.is_empty() && task.contains(by)) || named.iter().any(|n| n == str_of(x, "id"))
            }
        });
        (!newer).then(|| format!("{} rejected {} ({}), and nothing of it has changed since", str_of(&s["rejected"], "role"), id, by))
    })
}
/// roles of the team that have done nothing so far
pub fn unused(rec: &Value) -> Vec<String> {
    let did = |n: &str| rec["subs"].as_array().into_iter().flatten().any(|s| str_of(s, "role").eq_ignore_ascii_case(n) && s["status"] == json!("done"));
    rec["roster"].as_array().into_iter().flatten().map(|r| str_of(r, "name").to_string()).filter(|n| !did(n)).collect()
}
/// what the architect is told about it at the start
pub fn told(rec: &Value) -> String {
    match judge_of(rec, &Value::Null) {
        Some(j) if on(rec) => format!(
            "Every finished piece of code goes to the {} before it goes into the folder: Vabrik asks by itself, so you need not. You get the verdict and the reasons with the report. After a REJECT, delegate the fix with the same board_id: it goes on from the rejected files. An APPROVE does not lift a REJECT as long as nothing has changed.\n",
            str_of(j, "name")
        ),
        _ => String::new(),
    }
}
/// the first lines of a judge's brief: where it stands
pub fn place(cwd: &Path, runs: bool) -> String {
    format!(
        "Your working folder is {}: a copy that was made for you, with the work you judge in it. {} Nothing you change there is kept.\n\n",
        cwd.display(),
        if runs { "You may run commands there: build it and run its tests where that tells you more than reading." } else { "You can only read there." }
    )
}

fn quoted(t: &str) -> String {
    t.lines().map(|l| format!("> {}", l)).collect::<Vec<_>>().join("\n")
}
/// what the judge is asked
fn brief(rec: &Value, s: &Value, diff: &str) -> String {
    let id = str_of(s, "id");
    let subs = rec["subs"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let mut b = format!("Judge this piece of work before it goes into the project: {} by the {} on {}.\n\nWhat was asked:\n{}\n", id, str_of(s, "role"), str_of(s, "modelLabel"), quoted(&whole(str_of(s, "task"), ASKED)));
    let done = rec["board"].as_array().into_iter().flatten().find(|t| t["id"] == s["board"]).map(|t| str_of(t, "done")).unwrap_or("");
    if !done.is_empty() {
        b.push_str(&format!("\nIt is done when:\n{}\n", quoted(done)));
    }
    b.push_str(&format!("\nWhat the {} says about it (look for yourself, its word is not enough):\n{}\n", str_of(s, "role"), quoted(&whole(str_of(s, "report"), SAID))));
    let l = paths(s);
    b.push_str(&format!("\nFiles it changed: {}{}\n", l.iter().take(60).copied().collect::<Vec<_>>().join(", "), if l.len() > 60 { format!(" and {} more", l.len() - 60) } else { String::new() }));
    let t: Vec<&str> = l.iter().copied().filter(|p| is_test(p)).take(30).collect();
    if !t.is_empty() {
        b.push_str(&format!("\nIt changed tests, or what they are measured against: {}. Look at each of them: a test that was made easier, switched off or bent to fit the code is a reason to reject, unless the task asked for it.\n", t.join(", ")));
    }
    // (what was wrong with it before: each point has to be answered)
    let mut had: Vec<&str> = vec![];
    for x in subs.iter().filter(|x| s["after"] == x["id"] || (s["board"].is_string() && x["board"] == s["board"]) || str_of(s, "task").contains(str_of(x, "id"))) {
        let by = str_of(&x["rejected"], "by");
        if by.is_empty() || x["id"] == s["id"] || had.contains(&by) {
            continue;
        }
        if let Some(r) = subs.iter().find(|r| str_of(r, "id") == by) {
            had.push(by);
            b.push_str(&format!("\nIt was rejected before ({}). Go through these points one by one and say for each whether it is fixed:\n{}\n", by, quoted(&whole(str_of(r, "report"), BEFORE))));
        }
    }
    if !diff.trim().is_empty() {
        let n = diff.chars().count();
        let cut: String = diff.chars().take(DIFF).collect();
        b.push_str(&format!("\nThe change{}:\n```diff\n{}\n```\n", if n > DIFF { format!(" (its first {} of {} letters; the rest is in the files)", DIFF, n) } else { String::new() }, cut.trim_end()));
    }
    b.push_str("\nCheck that it does what was asked, that it works, and that nothing in it is faked, left out or switched off to look finished. Begin with what is wrong, the worst first: the file and line, what happens because of it, and what would fix it. Put small remarks that should not keep it out into a list of their own. Say what you ran and what you only read.");
    b
}
/// the message a judge gets. `at`: its copy, and whether it may run things there. `sent`: Vabrik asks, about one piece
pub fn question(project: &str, role: &str, task: &str, files: &[String], at: Option<(&Path, bool)>, sent: bool) -> String {
    let mut b = match at {
        Some((p, runs)) => place(p, runs),
        None => "The work you judge is in your working folder already. You can only read there.\n\n".to_string(),
    };
    b.push_str(&format!("Question for the {} of the project \"{}\":\n{}\n", role, project, task));
    if !files.is_empty() {
        b.push_str(&format!("\nFiles to look at: {}\n", files.join(", ")));
    }
    b.push_str("\nWhen done, reply with your report. If something you need is missing, start the reply with BLOCKED: and what it is. If you decline, start it with DECLINED: and the reason.");
    if sent || !crate::notes::sub_ids_in(task).is_empty() {
        b.push('\n');
        b.push_str(VERDICT_RULE);
    }
    b
}

impl Shared {
    /// what a judge looks at when the architect asks it: the one piece its question names, else the folder as it stands (""), for one that
    /// may run something there
    pub(crate) fn look_for(&self, pid: &str, role: &Value, task: &str) -> Option<String> {
        if !can_try(role) {
            return None;
        }
        let named = crate::notes::sub_ids_in(task);
        let c = self.lock();
        let subs = c.projects.recs.get(pid)?["subs"].as_array()?;
        let open: Vec<&Value> = subs.iter().filter(|s| named.iter().any(|n| n == str_of(s, "id")) && s["worktree"]["branch"].is_string() && s["worktree"]["discarded"] != json!(true) && !s["applied"].is_object()).collect();
        match open[..] {
            [] => tries(role).then(String::new),
            [s] => Some(str_of(&s["worktree"], "branch").to_string()),
            // (several that do not lie in one folder: it reads their changes in the question)
            _ => None,
        }
    }

    /// the copy a judge works in: of that branch, or of the folder as it stands
    pub(crate) fn look_copy(self: &Arc<Self>, pid: &str, id: &str, folder: &Path, branch: &str, runs: bool) -> Option<PathBuf> {
        if !self.git_top(folder) {
            return None;
        }
        let at = if branch.is_empty() { crate::asis::as_is(&self.cfg, folder).map(|a| a.commit) } else { Ok(branch.to_string()) };
        let path = self.cfg.state_dir.join("worktrees").join(pid).join(id);
        let _ = std::fs::create_dir_all(path.parent()?);
        match at.and_then(|c| git(&self.cfg, &["worktree", "add", "-q", "--detach", &path.to_string_lossy(), &c], folder)) {
            Ok(_) => {
                let w = json!({"path": path.to_string_lossy(), "runs": runs, "branch": branch});
                self.sub_update(pid, id, |s| s["look"] = w);
                crate::asis::corner(&path);
                Some(path)
            }
            Err(e) => {
                dlog(&format!("judge {}: no copy of its own, it reads the folder: {}", id, crate::projects::one_line(&e, 200)));
                None
            }
        }
    }
    pub(crate) fn look_end(self: &Arc<Self>, pid: &str, id: &str, folder: &Path, p: &Path) {
        self.sub_update(pid, id, |s| s["look"]["path"] = Value::Null);
        self.copy_remove(pid, folder, p);
    }

    /// where the next try of a rejected piece begins: a state, and the files on it. That is what the folder holds now with the rejected
    /// change on top, as long as the two fit together; else that piece as it was
    pub(crate) fn goes_from(&self, pid: &str, old: &str, folder: &Path) -> Option<(String, String)> {
        let (_, s) = self.find_sub(old).ok().filter(|(p, s)| p == pid && s["worktree"].is_object() && s["worktree"]["discarded"] != json!(true))?;
        let (base, branch) = (str_of(&s["worktree"], "base").to_string(), str_of(&s["worktree"], "branch").to_string());
        git(&self.cfg, &["rev-parse", "--verify", &format!("{}^{{commit}}", branch)], folder).ok()?;
        let both = crate::asis::as_is(&self.cfg, folder).ok().and_then(|a| {
            let o = git(&self.cfg, &["merge-tree", "--write-tree", &format!("--merge-base={}", base), &a.commit, &branch], folder).ok()?;
            let t = String::from_utf8_lossy(&o).lines().next().unwrap_or("").trim().to_string();
            (t.len() >= 40 && t.chars().all(|c| c.is_ascii_hexdigit())).then_some((a.commit, t))
        });
        Some(both.unwrap_or((base, branch)))
    }
    /// what the one who goes on from it is told: what was found, whole
    pub(crate) fn after_told(&self, pid: &str, old: &str) -> Option<String> {
        let c = self.lock();
        let subs = c.projects.recs.get(pid)?["subs"].as_array()?;
        let s = subs.iter().find(|s| str_of(s, "id") == old)?;
        if half(s) {
            return Some(format!("\n\n(This goes on from work that was not finished ({}: {}): its files are in your folder already. Look at them first, and go on from there.)", old, crate::projects::one_line(str_of(s, "error"), 200)));
        }
        if crate::tested::red(s) && !crate::notes::rejected(s) {
            return Some(format!("\n\n(This goes on from work whose tests failed ({}): its files are in your folder already. Change what has to change and leave the rest as it is. The first thing that went wrong:\n{})", old, str_of(&s["tested"], "what")));
        }
        if !crate::notes::rejected(s) {
            return Some(format!("\n\n(This goes on from finished work of your role that is not in the project's folder yet ({}): its files are in your folder already. Change what has to change and leave the rest as it is.)", old));
        }
        let by = subs.iter().find(|x| x["id"] == s["rejected"]["by"])?;
        Some(format!(
            "\n\n(This goes on from work that was rejected ({}): its files are in your folder already. Change what has to change and leave the rest as it is. In your report, go through what was found, point by point, and say how each is fixed. If you are sure a point is wrong, prove it with a test. What the {} found:\n{})",
            old,
            str_of(by, "role"),
            whole(str_of(by, "report"), REVIEW)
        ))
    }

    /// the pieces somebody approved: that is written on them, and an older REJECT on them is lifted (nothing came here that does not count)
    pub(crate) fn approve_pieces(self: &Arc<Self>, pid: &str, by: &Value, named: &[String]) -> Vec<String> {
        let j = json!({"verdict": "APPROVE", "by": by["id"], "role": by["role"], "modelLabel": by["modelLabel"], "at": now_ms()});
        let mut out = vec![];
        let _ = self.with_proj(pid, |r| {
            for x in r["subs"].as_array_mut().into_iter().flatten() {
                if x["id"] == by["id"] || !named.iter().any(|n| x["id"] == json!(n)) || matches!(str_of(x, "kind"), "ask" | "dispatch") {
                    continue;
                }
                x["judged"] = j.clone();
                if crate::notes::rejected(x) {
                    x["rejectedBefore"] = x["rejected"].take();
                    out.push(format!("(The REJECT on {} is lifted: it was changed since, and is approved now.)", str_of(x, "id")));
                }
            }
            Ok(())
        });
        out
    }
    /// what was approved after it had waited goes in
    pub(crate) fn approved_in(self: &Arc<Self>, pid: &str, named: &[String]) {
        let l: Vec<Value> = {
            let c = self.lock();
            let subs = c.projects.recs.get(pid).and_then(|r| r["subs"].as_array());
            subs.into_iter().flatten().filter(|s| named.iter().any(|n| s["id"] == json!(n)) && piece(s) && approved(s) && !s["applied"].is_object()).cloned().collect()
        };
        for s in l {
            let _ = self.mq_enqueue(pid, &s);
            self.after_try(pid, &s);
        }
        self.mq_auto_next(pid);
    }

    /// a finished piece goes to the judge; None: this one goes to none
    pub(crate) fn judge_piece(self: &Arc<Self>, sp: &SubSpec, s: &Value) -> Option<Value> {
        let rec = self.lock().projects.recs.get(&sp.pid).cloned()?;
        // (what its tests say is wrong needs no judge to say it again: tested.rs)
        if !wants(&rec, s) || crate::tested::red(s) || self.stops_of(&sp.parent) != sp.stops {
            return None;
        }
        let judge = judge_of(&rec, &s["model"])?.clone();
        let id = str_of(s, "id").to_string();
        self.sub_update(&sp.pid, &id, |x| x["judging"] = json!(true));
        let diff = self.sub_diff(&id).map(|d| str_of(&d, "diff").to_string()).unwrap_or_default();
        let task = brief(&rec, s, &diff);
        let fin = self.run_sub(SubSpec { role: judge, task, files: vec![], kind: "ask".into(), board: None, done: String::new(), contract: None, sess_dir: None, base: None, from: None, after: None, folder: None, fresh: true, passed: vec![],
            cloud: None, look: s["worktree"]["branch"].as_str().filter(|b| !b.is_empty()).map(String::from), of: Some(id.clone()), stepped: Value::Null, pair: Value::Null, ..sp.clone() });
        // (the app is closing: it goes to a judge when it is open again)
        if self.quitting.load(std::sync::atomic::Ordering::SeqCst) {
            return None;
        }
        let v = verdict_of(str_of(&fin, "report")).filter(|_| fin["status"] == json!("done"));
        let why = match (v, str_of(&fin, "status")) {
            (Some(_), _) => String::new(),
            (None, "done") => "its report ends without one".into(),
            (None, "refused") => "it declined".into(),
            (None, st) => format!("{} {}", st, crate::projects::one_line(str_of(&fin, "error"), 160)).trim().to_string(),
        };
        let j = json!({"verdict": v, "by": fin["id"], "role": fin["role"], "modelLabel": fin["modelLabel"], "at": now_ms(), "why": why});
        self.sub_update(&sp.pid, &id, |x| {
            x["judged"] = j;
            x["judging"] = Value::Null;
        });
        Some(fin)
    }

    /// the verdict on a piece is written down where it belongs; what the architect reads of it, and whether the piece stays out
    pub(crate) fn judged_say(self: &Arc<Self>, pid: &str, s: &Value, j: &Value) -> (String, Vec<String>) {
        let who = format!("[{} on {}] ", str_of(j, "role"), str_of(j, "modelLabel"));
        let (id, tid) = (str_of(s, "id"), str_of(s, "board"));
        if j["status"] == json!("refused") {
            return (format!("{}declined to judge {}, and that is final: ask neither it nor another role again. The work stays out of the folder until the owner puts it in: tell the owner.\n", who, id), vec![]);
        }
        let Some(v) = verdict_of(str_of(j, "report")).filter(|_| j["status"] == json!("done")) else {
            return (format!("{}came to no verdict on {} ({}). The work does not go into the folder by itself: ask the {} again with \"review of {}\", or tell the owner.\n", who, id, str_of(&self.find_sub(id).map(|x| x.1["judged"].clone()).unwrap_or_default(), "why"), str_of(j, "role"), id), vec![]);
        };
        self.board_verdict(pid, j, v);
        let (lines, rejects) = self.link_reviews_v(pid, j);
        let mut t = format!("{}judged {}:\n{}\n", who, id, whole(str_of(j, "report"), REVIEW));
        for l in lines {
            t.push_str(&l);
            t.push('\n');
        }
        if v == "REJECT" {
            let (own, how) = (s["worktree"].is_object(), if tid.is_empty() { String::new() } else { format!(" with board_id \"{}\"", tid) });
            t.push_str(&format!("({} To have it fixed, delegate to the {}{}: it goes on from these files.)\n", if own { "It stays out of the folder." } else { "It is in the folder already, for this project has no git." }, str_of(s, "role"), how));
        }
        // (the change stood in its brief: it is on the branch, and need not be kept twice)
        self.sub_update(pid, str_of(j, "id"), |x| {
            let task = str_of(x, "task").to_string();
            if let (Some(a), Some(b)) = (task.find("```diff\n"), task.rfind("\n```\n")) {
                if a < b {
                    x["task"] = json!(format!("{}(the change is on the branch of {})\n{}", &task[..a], id, &task[b + 5..]));
                }
            }
        });
        (t, rejects)
    }

    /// a finished piece that no call of the architect waits for: judged, and into the queue unless it was rejected. What the judge said
    pub(crate) fn take_in(self: &Arc<Self>, sp: &SubSpec, s: &Value) -> String {
        let (said, rejects) = self.judge_piece(sp, s).map(|j| self.judged_say(&sp.pid, s, &j)).unwrap_or_default();
        let out = !rejects.is_empty() || crate::tested::red(s);
        self.after_try(&sp.pid, s);
        if !out {
            let _ = self.mq_enqueue(&sp.pid, &self.find_sub(str_of(s, "id")).map(|x| x.1).unwrap_or(s.clone()));
            self.mq_auto_next(&sp.pid);
        }
        said
    }
    /// what was with a judge when the app was closed goes to one again
    pub(crate) fn judge_again(self: &Arc<Self>) {
        let l: Vec<(String, Value)> = self.lock().projects.recs.iter().flat_map(|(p, r)| r["subs"].as_array().into_iter().flatten().filter(|s| s["judging"] == json!(true) && piece(s)).map(|s| (p.clone(), s.clone())).collect::<Vec<_>>()).collect();
        for (pid, s) in l {
            let parent = str_of(&s, "parent").to_string();
            let sp = SubSpec { stops: self.stops_of(&parent), pid, parent, ..Default::default() };
            let me = self.clone();
            let job = self.team_again(&sp);
            std::thread::spawn(move || {
                let said = me.take_in(&sp, &s);
                me.team_told(&sp, job, &said);
                me.emit_projects();
            });
        }
    }
    /// a piece that went on from another one holds all of it: the old copy goes. (Good work stays until the new one is as good)
    pub(crate) fn after_try(self: &Arc<Self>, pid: &str, s: &Value) {
        if let Some(old) = s["after"].as_str().filter(|_| s["status"] == json!("done") && s["worktree"].is_object()) {
            let good = || {
                let c = self.lock();
                let Some(r) = c.projects.recs.get(pid) else { return false };
                r["subs"].as_array().into_iter().flatten().find(|x| x["id"] == s["id"]).is_some_and(|x| !bad(x) && waits(r, x).is_none())
            };
            if self.find_sub(old).is_ok_and(|(p, o)| p == pid && o["worktree"].is_object() && !o["applied"].is_object() && o["worktree"]["discarded"] != json!(true) && (bad(&o) || good())) {
                let _ = self.sub_discard(old);
            }
        }
    }

    /// the owner's switch
    pub fn project_judging(self: &Arc<Self>, pid: &str, on: bool) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            r["judging"] = json!(if on { "each" } else { "off" });
            // (from now on it is as the person set it: autoteam.rs)
            if r["auto"].is_object() {
                r["auto"]["judgeOff"] = Value::Null;
            }
            Ok(())
        })?;
        // (what only waited for a verdict goes in now)
        if !on {
            self.mq_auto_next(pid);
        }
        self.write_roster_file(pid);
        self.project_get(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(n: &str, may: &str, m: &str) -> Value {
        json!({"name": n, "permission": may, "model": {"provider": "local", "id": m}})
    }
    fn work(id: &str, board: &str, file: &str) -> Value {
        json!({"id": id, "board": board, "role": "coder", "kind": "delegate", "status": "done", "model": {"provider": "local", "id": "a"}, "task": "make it", "report": "made", "changed": [{"path": file, "change": "added"}],
            "worktree": {"branch": format!("od/{}", id), "path": "x", "base": "b"}, "applied": null, "override": null, "review": null, "rejected": null, "ended": 100})
    }
    fn team() -> Value {
        json!({"roster": [role("coder", "run", "a"), role("judge", "read", "a"), role("second judge", "read", "b")], "subs": [], "board": []})
    }
    #[test]
    fn who_is_judged_and_by_whom() {
        let mut r = team();
        let s = work("sub-0000000001", "t-1", "src/a.rs");
        assert_eq!(str_of(judge_of(&r, &s["model"]).unwrap(), "name"), "second judge");
        assert!(wants(&r, &s) && !wants(&r, &work("sub-0000000002", "t-1", "art/a.png")));
        for (k, v) in [("kind", json!("ask")), ("status", json!("failed")), ("role", json!("judge"))] {
            let mut x = s.clone();
            x[k] = v;
            assert!(!wants(&r, &x), "{}", k);
        }
        r["judging"] = json!("off");
        assert!(!wants(&r, &s) && told(&r).is_empty() && waits(&r, &s).is_none());
        // a judge that may write is no judge here, and a team without one goes on as before
        assert!(!wants(&json!({"roster": [role("coder", "run", "a"), role("judge", "run", "b")]}), &s));
        assert!(tries(&role("judge", "read", "a")) && !tries(&json!({"name": "judge", "permission": "read", "tries": false})) && !tries(&role("coder", "read", "a")) && !tries(&role("judge", "run", "a")));
    }
    #[test]
    fn an_approve_does_not_lift_a_reject_on_the_same_files() {
        let mut a = work("sub-00000000aa", "t-1", "a.rs");
        a["rejected"] = json!({"by": "sub-00000000f1", "role": "judge", "at": 200});
        let look = json!({"id": "sub-00000000f2", "task": "look again at sub-00000000aa", "report": "fine\nVERDICT: APPROVE"});
        assert!(void(&[a.clone()], &look).unwrap().contains("nothing of it has changed since"));
        // (a piece that was there before, and one of another task)
        assert!(void(&[a.clone(), work("sub-00000000ab", "t-1", "a.rs")], &look).is_some());
        let later = |board: &str, more: Value| {
            let mut x = work("sub-00000000ac", board, "a.rs");
            x["ended"] = json!(300);
            for (k, v) in more.as_object().unwrap() {
                x[k] = v.clone();
            }
            x
        };
        assert!(void(&[a.clone(), later("t-9", json!({}))], &look).is_some());
        for x in [later("t-1", json!({})), later("t-9", json!({"after": "sub-00000000aa"})), later("t-9", json!({"task": "fix what sub-00000000f1 found"}))] {
            assert_eq!(void(&[a.clone(), x], &look), None);
        }
        // (what Vabrik sent it is about that one piece, whatever else its words name)
        assert_eq!(void(&[a.clone()], &json!({"id": "x", "of": "sub-00000000ad", "task": "sub-00000000aa", "report": "VERDICT: APPROVE"})), None);
        // the owner's word lifts it, and a REJECT needs nobody's leave
        let mut o = a.clone();
        o["override"] = json!({"at": 1});
        assert_eq!(void(&[o], &look), None);
        assert_eq!(void(&[a], &json!({"id": "x", "task": "sub-00000000aa", "report": "VERDICT: REJECT"})), None);
    }
    #[test]
    fn the_last_change_has_to_be_judged() {
        let mut r = team();
        let mut a = work("sub-00000000aa", "t-1", "a.rs");
        a["judged"] = json!({"verdict": "APPROVE"});
        r["subs"] = json!([a]);
        assert_eq!((missing(&r, "t-1"), missing(&r, "t-2")), (None, None));
        r["subs"].as_array_mut().unwrap().push(work("sub-00000000ab", "t-1", "b.rs"));
        assert!(missing(&r, "t-1").unwrap().contains("nobody has judged its last change (sub-00000000ab)"));
        r["subs"][1]["rejected"] = json!({"by": "x"});
        assert!(missing(&r, "t-1").unwrap().contains("was rejected") && goes_on(&r, "t-1", "coder").is_some() && goes_on(&r, "t-1", "painter").is_some());
        r["subs"][1]["applied"] = json!({"at": 1});
        assert!(goes_on(&r, "t-1", "coder").is_none());
        // good work that is not in the folder yet: only its own role goes on from it
        let o = r["subs"][1].as_object_mut().unwrap();
        (o.remove("applied"), o.remove("rejected"));
        let role = str_of(&r["subs"][1], "role").to_string();
        assert!(goes_on(&r, "t-1", &role).is_some_and(|s| str_of(s, "id") == "sub-00000000ab") && goes_on(&r, "t-1", "painter").is_none() && goes_on(&r, "t-2", &role).is_none());
        // ... unless the merge queue sent it back: it does not fit the folder any more
        r["queue"] = json!({"items": [{"sub": "sub-00000000ab", "state": "bounced"}]});
        assert!(goes_on(&r, "t-1", &role).is_none());
        r["subs"][1]["rejected"] = json!({"by": "x"});
        assert!(goes_on(&r, "t-1", &role).is_some());
        r["subs"][1].as_object_mut().unwrap().remove("rejected");
        r["queue"]["items"][0]["state"] = json!("ready");
        assert!(goes_on(&r, "t-1", &role).is_some());
        r["subs"][1]["worktree"]["discarded"] = json!(true);
        assert!(goes_on(&r, "t-1", &role).is_none());
        r["subs"][1]["worktree"]["discarded"] = json!(false);
        assert_eq!(unused(&r), ["judge", "second judge"]);
    }
    #[test]
    fn the_judge_hears_what_was_wrong_and_which_tests_changed() {
        let mut r = team();
        let mut a = work("sub-00000000aa", "t-1", "a.rs");
        a["rejected"] = json!({"by": "sub-00000000f1"});
        let mut b = work("sub-00000000ab", "t-1", "tests/limits.rs");
        b["after"] = json!("sub-00000000aa");
        r["subs"] = json!([a, {"id": "sub-00000000f1", "report": format!("{}\nthe loop never ends", "x".repeat(9_000))}, b]);
        r["board"] = json!([{"id": "t-1", "done": "it ends"}]);
        let t = brief(&r, &r["subs"][2], &"+ line\n".repeat(9_000));
        assert!(t.contains("> the loop never ends") && t.contains("It changed tests") && t.contains("tests/limits.rs") && t.contains("> it ends") && t.contains("letters; the rest is in the files"), "{}", t);
        let q = question("Garden", "judge", &t, &[], Some((Path::new("C:\\copy"), true)), true);
        assert!(q.starts_with("Your working folder is C:\\copy") && q.contains("You may run commands there") && q.ends_with(VERDICT_RULE) && !q.contains("answer briefly"));
        assert!(!question("Garden", "judge", "is it warm?", &[], None, false).contains("VERDICT"));
        assert!(!is_test("src/latest.rs") && !is_test("contest/a.rs") && is_test("game/tests/test_a.gd") && is_test("a.spec.ts"));
        assert_eq!(whole("short", 9), "short");
        assert!(whole(&format!("{}END", "a".repeat(100)), 30).ends_with("END"));
    }
    /// stopped in the middle, its files are on its branch: the same role goes on from them
    #[test]
    fn unfinished_work_is_gone_on_from() {
        for st in ["stopped", "failed"] {
            let mut r = team();
            let mut s = work("sub-1", "t-1", "a.rs");
            s["status"] = json!(st);
            r["subs"] = json!([s]);
            assert_eq!(goes_on(&r, "t-1", "coder").map(|s| str_of(s, "id")), Some("sub-1"), "{}", st);
            r["subs"][0]["worktree"]["discarded"] = json!(true);
            assert!(goes_on(&r, "t-1", "coder").is_none());
        }
    }
}
