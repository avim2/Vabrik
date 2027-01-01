// Merge queue (owner: finished branches queue per project and are processed one at a time). Each finished
// worktree branch becomes a queue item. Its "applied state" is snapshotted when it is queued (the folder's working tree as
// a commit, through a temporary index: the owner's folder, its index and its branches are not touched); one at a time,
// Vabrik then merges the branch onto that state in a temporary worktree, runs the project's test command and any hidden
// checks there, and the item is green only if all pass. Owner-click mode (the default): a green item waits for the
// owner's Apply; auto mode: Vabrik applies it at once (still only when nothing else locks it: a REJECT, an unreviewed
// always-verify model, failing hidden checks). A conflict or a failure bounces the item back to its board task (blocked,
// with the reason; a retry starts from the applied state the queue built), and after 2 bounces to the architect.
// Where the owner has chosen neither, the mode of the chat that handed the work out decides: in Auto+ and "Works by itself" it goes in
// by itself, elsewhere it waits.
// Applying one item re-queues the other green items (they were merged onto a state that no longer is the folder's).
use crate::chain::{NOTHING, chain_apply_record, git};
use crate::core::Shared;
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const MODES: [&str; 2] = ["click", "auto"];
/// how finished work comes into the folder: when the owner presses Apply, by itself, or as the chat's mode has it (nothing was chosen)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    Click,
    Itself,
    AsChat,
}
impl Way {
    pub fn word(self) -> &'static str {
        match self {
            Way::Click => "click",
            Way::Itself => "auto",
            Way::AsChat => "chat",
        }
    }
}
/// (a record from before has "click" whether somebody chose it or not)
pub fn way(rec: &Value) -> Way {
    match (str_of(&rec["queue"], "mode"), rec["queue"]["by"].is_string()) {
        ("auto", _) => Way::Itself,
        (_, true) => Way::Click,
        _ => Way::AsChat,
    }
}
/// what "as the chat's mode has it" means, in the window and on a phone
pub const AS_CHAT: &str = "In Auto, Auto+ and \"Works by itself\" it goes into the folder by itself, once its tests and the judge are through. In Manual and Edits it waits for you.";
/// does it go in with a commit of its own, once it is signed off? (pullfix.rs, `finish_here`)
pub fn commits(rec: &Value) -> bool {
    rec["pullConf"]["here"] == json!(true)
}
/// what that means
pub const COMMITS: &str = "Every piece goes into your folder and is committed, once the architect signed it off and its tests pass.";
/// how the note of finished work begins that could not go in by itself
const STAYS: &str = "not applied automatically: ";
/// so often a piece is tested anew because the folder changed under it
const AGAIN: u64 = 3;
/// so long a new piece waits for finished work that is on its way into the folder
const SETTLE_MS: u64 = 180_000;
pub const BOUNCES_TO_ARCHITECT: u64 = 2;
const KEEP_ITEMS: usize = 200;
const ACTIVE: [&str; 3] = ["queued", "merging", "testing"];

static WORKERS: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// startup: items that were merging or testing when the app closed go back to the queue (their temporary copies are gone)
pub fn recover_record(r: &mut Value) -> bool {
    let mut ch = false;
    if let Some(a) = r["queue"]["items"].as_array_mut() {
        for it in a.iter_mut() {
            if matches!(str_of(it, "state"), "merging" | "testing") {
                it["state"] = json!("queued");
                it["note"] = json!("re-queued: the app was closed while it was being tested");
                ch = true;
            }
            // (a repair that was on its way to its pull request when the app closed: nobody knows whether it arrived, so it goes again)
            if it["pull"].is_string() && it["state"] == json!("ready") && it["pullTried"] == json!(true) && it["pullNote"].is_null() {
                it["pullTried"] = json!(false);
                ch = true;
            }
        }
    }
    ch
}

/// the folder as it is, committed or not, as a commit (asis.rs: what is too large or holds keys stays out, and nothing in the folder changes)
pub fn snapshot(cfg: &Config, folder: &Path, tag: &str) -> Result<String, String> {
    let c = crate::asis::as_is(cfg, folder)?.commit;
    // a ref keeps the snapshot from garbage collection while the item lives
    git(cfg, &["update-ref", &format!("refs/opendesk/queue/{}", tag), &c], folder)?;
    Ok(c)
}

fn item_mut<'a>(r: &'a mut Value, qid: &str) -> Option<&'a mut Value> {
    r["queue"]["items"].as_array_mut().and_then(|a| a.iter_mut().find(|i| i["id"] == json!(qid)))
}

impl Shared {
    pub(crate) fn mq_set(&self, pid: &str, qid: &str, f: impl FnOnce(&mut Value)) {
        let mut change: Option<(String, Value)> = None;
        let _ = self.with_proj(pid, |r| {
            if let Some(i) = item_mut(r, qid) {
                let old = str_of(i, "state").to_string();
                f(i);
                change = Some((old, i.clone()));
            }
            Ok(())
        });
        self.emit_projects();
        // the run timeline: the item's state change as bars and marks on the merge queue lane
        if let Some((old, it)) = change {
            self.tl_mq(pid, &it, &old, str_of(&it, "state"));
        }
    }
    fn mq_item(&self, pid: &str, qid: &str) -> Option<Value> {
        self.lock().projects.recs.get(pid).and_then(|r| r["queue"]["items"].as_array().and_then(|a| a.iter().find(|i| i["id"] == json!(qid)).cloned()))
    }
    pub(crate) fn mq_item_for_sub(&self, pid: &str, sub: &str) -> Option<Value> {
        self.lock().projects.recs.get(pid).and_then(|r| r["queue"]["items"].as_array().and_then(|a| a.iter().rev().find(|i| i["sub"] == json!(sub)).cloned()))
    }

    /// a finished branch joins its project's queue (its applied state is taken now); None = no branch to queue
    pub(crate) fn mq_enqueue(self: &Arc<Self>, pid: &str, sub: &Value) -> Option<String> {
        if sub["status"] != json!("done") || !sub["worktree"].is_object() || sub["worktree"]["discarded"] == json!(true) {
            return None;
        }
        let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder")))?;
        let sid = str_of(sub, "id").to_string();
        if self.mq_item_for_sub(pid, &sid).is_some() {
            return None;
        }
        let qn = self.with_proj(pid, |r| {
            let n = r["queue"]["seq"].as_u64().unwrap_or(0) + 1;
            if !r["queue"].is_object() {
                r["queue"] = json!({"mode": "click", "items": []});
            }
            r["queue"]["seq"] = json!(n);
            Ok(n)
        });
        let Ok(qn) = qn else { return None };
        let qid = format!("q-{}", qn);
        // a repair of a pull request is not about the folder: it is tested where its copy began, on that branch (pullfix.rs)
        let pull = self.lock().projects.recs.get(pid).and_then(|r| r["board"].as_array()?.iter().find(|t| t["id"] == sub["board"]).map(|t| t["pull"].clone())).unwrap_or_default();
        let s = if pull.is_string() { Ok(str_of(&sub["worktree"], "base").to_string()) } else { snapshot(&self.cfg, &folder, &qid) };
        // (where that fails it is tried again at its turn, and then the item says why: mq_process)
        let s = s.map_or_else(|e| { dlog(&format!("merge queue: no snapshot for {}: {}", sid, e)); Value::Null }, |s| json!(s));
        let item = json!({"id": qid, "n": qn, "sub": sid, "task": sub["board"], "role": sub["role"], "modelLabel": sub["modelLabel"], "branch": sub["worktree"]["branch"],
            "state": "queued", "applied_state": s, "queued": now_ms(), "started": null, "ended": null, "tests": null, "holdout": null, "reason": null, "note": null, "pull": pull});
        let _ = self.with_proj(pid, |r| {
            if !r["queue"]["items"].is_array() {
                r["queue"]["items"] = json!([]);
            }
            let a = r["queue"]["items"].as_array_mut().unwrap();
            a.push(item.clone());
            crate::projects::keep_last(a, KEEP_ITEMS, |i| matches!(str_of(i, "state"), "applied" | "discarded" | "pushed"));
            Ok(())
        });
        self.emit_projects();
        self.tl_mq(pid, &item, "", "queued");
        self.mq_kick(pid);
        let then = if self.mq_goes_in(pid, sub) { "and it goes into the folder by itself if they pass" } else { "and it can be applied only if they pass" };
        Some(format!("(Merge queue: {} queued as {}; Vabrik merges it onto the folder's current state, runs the tests there, {}.)", sid, qid, then))
    }

    /// does this finished work go into the folder without the owner's Apply? (What a company's cloud made does so only where the owner has
    /// chosen it, and nothing does in a project that stays on this PC: `free_here`)
    pub(crate) fn mq_goes_in(&self, pid: &str, s: &Value) -> bool {
        // (a project made out of one wish, or one that is set to do everything, has a way of its own: what is signed off goes in there, and is
        // committed with it. pullfix.rs, `finish_here`)
        let (w, own) = self.lock().projects.recs.get(pid).map_or((Way::Click, false), |r| (way(r), crate::pullfix::here(r)));
        match w {
            Way::AsChat if own => false,
            Way::Itself => true,
            Way::Click => false,
            Way::AsChat => s["cloudRun"].is_null() && s["inCloud"] != json!(true) && self.free_here(pid, str_of(s, "parent")) >= crate::freedom::Freedom::Auto,
        }
    }
    /// the folder changed after this one was tested: it is merged and tested once more on what the folder holds now. `want`: the owner has
    /// pressed Apply, so it goes in when that passes
    fn mq_again(self: &Arc<Self>, pid: &str, qid: &str, want: bool) -> bool {
        let Some(it) = self.mq_item(pid, qid).filter(|i| i["again"].as_u64().unwrap_or(0) < AGAIN) else { return false };
        let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
        if let Some(w) = it["work"].as_str() {
            self.mq_drop_work(&folder, Path::new(w));
        }
        self.mq_set(pid, qid, |i| {
            i["again"] = json!(i["again"].as_u64().unwrap_or(0) + 1);
            i["want"] = json!(want || i["want"] == json!(true));
            i["state"] = json!("queued");
            (i["applied_state"], i["work"]) = (Value::Null, Value::Null);
            i["note"] = json!("The folder changed meanwhile, so it is tested once more.");
        });
        self.mq_kick(pid);
        true
    }
    /// is the folder another one than the one this was merged onto?
    fn mq_moved(&self, pid: &str, it: &Value) -> bool {
        let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
        let tree = |c: &str| git(&self.cfg, &["rev-parse", &format!("{}^{{tree}}", c)], &folder).map(|o| String::from_utf8_lossy(&o).trim().to_string());
        let was = str_of(it, "applied_state");
        !was.is_empty() && snapshot(&self.cfg, &folder, str_of(it, "id")).and_then(|c| Ok(tree(&c)? != tree(was)?)).unwrap_or(false)
    }
    /// A new piece begins with what the folder holds. Finished work that goes in by itself is let in first: a coder who began five seconds too
    /// early once wrote for a quarter of an hour on files that were old by then
    pub(crate) fn mq_settled(&self, pid: &str, stop: &dyn Fn() -> bool) {
        let end = now_ms() + SETTLE_MS;
        while now_ms() < end && !stop() {
            let on_its_way: Vec<Value> = {
                let c = self.lock();
                let Some(r) = c.projects.recs.get(pid).filter(|r| way(r) != Way::Click) else { return };
                let moving = |i: &&Value| i["pull"].is_null() && (ACTIVE.contains(&str_of(i, "state")) || i["state"] == json!("ready") && !str_of(i, "note").starts_with(STAYS) && now_ms().saturating_sub(i["ended"].as_u64().unwrap_or(0)) < 5000);
                let items = r["queue"]["items"].as_array().into_iter().flatten().filter(moving);
                items.filter_map(|i| r["subs"].as_array()?.iter().find(|s| s["id"] == i["sub"] && crate::judged::waits(r, s).is_none()).cloned()).collect()
            };
            if !on_its_way.iter().any(|s| self.mq_goes_in(pid, s)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    }
    /// a chat's mode was changed: what is ready and needs nobody any more in the new one goes in
    pub(crate) fn mq_mode(self: &Arc<Self>) {
        let l: Vec<String> = self.lock().projects.recs.iter().filter(|(_, r)| way(r) == Way::AsChat && r["queue"]["items"].as_array().is_some_and(|a| a.iter().any(|i| i["state"] == json!("ready")))).map(|(p, _)| p.clone()).collect();
        if !l.is_empty() {
            let me = self.clone();
            std::thread::spawn(move || l.iter().for_each(|p| me.mq_auto_next(p)));
        }
    }

    /// one worker per project processes the queue in order
    pub(crate) fn mq_kick(self: &Arc<Self>, pid: &str) {
        {
            let mut w = WORKERS.lock().unwrap_or_else(|e| e.into_inner());
            let set = w.get_or_insert_with(HashSet::new);
            if !set.insert(pid.to_string()) {
                return;
            }
        }
        let me = self.clone();
        let p = pid.to_string();
        std::thread::spawn(move || {
            loop {
                if me.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let next = me.lock().projects.recs.get(&p).and_then(|r| r["queue"]["items"].as_array().and_then(|a| a.iter().find(|i| i["state"] == json!("queued")).map(|i| str_of(i, "id").to_string())));
                let Some(q) = next else { break };
                me.mq_process(&p, &q);
            }
            let mut w = WORKERS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(s) = w.as_mut() {
                s.remove(&p);
            }
            drop(w);
            // an item queued between the last look and leaving: start again
            let more = me.lock().projects.recs.get(&p).map(|r| r["queue"]["items"].as_array().map(|a| a.iter().any(|i| i["state"] == json!("queued"))).unwrap_or(false)).unwrap_or(false);
            if more && !me.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                me.mq_kick(&p);
            }
        });
    }

    fn mq_process(self: &Arc<Self>, pid: &str, qid: &str) {
        let Some(rec) = self.lock().projects.recs.get(pid).cloned() else { return };
        let Some(it) = self.mq_item(pid, qid) else { return };
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let sub = str_of(&it, "sub").to_string();
        let gone = rec["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).cloned()).map(|s| !s["worktree"].is_object() || s["worktree"]["discarded"] == json!(true) || s["applied"].is_object()).unwrap_or(true);
        if gone {
            self.mq_set(pid, qid, |i| {
                i["state"] = json!("discarded");
                i["ended"] = json!(now_ms());
            });
            return;
        }
        self.mq_set(pid, qid, |i| {
            i["state"] = json!("merging");
            i["started"] = json!(now_ms());
        });
        // re-queued items take the folder's state again now
        let s = match it["applied_state"].as_str().filter(|s| !s.is_empty()) {
            Some(s) => s.to_string(),
            None if it["pull"].is_string() => rec["subs"].as_array().into_iter().flatten().find(|s| s["id"] == json!(sub)).map(|s| str_of(&s["worktree"], "base").to_string()).unwrap_or_default(),
            None => match snapshot(&self.cfg, &folder, qid) {
                Ok(s) => s,
                Err(e) => return self.mq_bounce(pid, qid, &format!("Vabrik could not take the folder's state: {}", e), false),
            },
        };
        let path = self.cfg.state_dir.join("worktrees").join(pid).join(format!("{}-{}", qid, rand_hex(2)));
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let ps = path.to_string_lossy().into_owned();
        // no line-ending conversion in the merged copy: Apply copies its files byte for byte into the folder
        if let Err(e) = git(&self.cfg, &["-c", "core.autocrlf=false", "worktree", "add", "--detach", "-q", &ps, &s], &folder) {
            return self.mq_bounce(pid, qid, &format!("git worktree add failed: {}", e), false);
        }
        self.mq_set(pid, qid, |i| {
            i["applied_state"] = json!(s);
            i["work"] = json!(ps);
        });
        let hooks = self.cfg.state_dir.join("no-hooks");
        let hp = format!("core.hooksPath={}", hooks.to_string_lossy());
        let branch = str_of(&it, "branch").to_string();
        // the branch's own changes (from the commit its worktree was made from) go onto the applied state, three-way:
        // snapshots are siblings on HEAD, so a plain merge would see a retry's base as unrelated
        let sub_base = rec["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).map(|s| str_of(&s["worktree"], "base").to_string())).unwrap_or_default();
        let mut there = false;
        let m: Result<(), String> = if sub_base.is_empty() {
            git(&self.cfg, &["-c", "core.autocrlf=false", "-c", "user.name=Vabrik", "-c", "user.email=vabrik@localhost", "-c", "commit.gpgsign=false", "-c", &hp, "merge", "--no-ff", "--no-edit", "-q", &branch], &path).map(|_| ())
        } else {
            (|| {
                let pf = self.cfg.state_dir.join("worktrees").join(pid).join(format!("{}.patch", qid));
                if !crate::saved::patch(&self.cfg, &[&sub_base, &branch], &path, &pf)? {
                    let _ = std::fs::remove_file(&pf);
                    return Ok(());
                }
                let r = git(&self.cfg, &["-c", "core.autocrlf=false", "apply", "--3way", "--index", "--whitespace=nowarn", &pf.to_string_lossy()], &path);
                let _ = std::fs::remove_file(&pf);
                r?;
                // (the folder has this already: there is nothing to write down, and nothing went wrong)
                if git(&self.cfg, &["diff", "--cached", "--name-only"], &path)?.is_empty() {
                    there = it["pull"].is_null();
                    return if there { Ok(()) } else { Err("the pull request has this change already".into()) };
                }
                git(&self.cfg, &["-c", "user.name=Vabrik", "-c", "user.email=vabrik@localhost", "-c", "commit.gpgsign=false", "-c", &hp, "commit", "-q", "--no-verify", "-m", &format!("merge queue {}: {}", qid, branch)], &path).map(|_| ())
            })()
        };
        if let Err(e) = m {
            let mut files = git(&self.cfg, &["diff", "--name-only", "--diff-filter=U"], &path).map(|o| String::from_utf8_lossy(&o).lines().map(String::from).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            if files.is_empty() {
                // "error: c.txt: already exists in index" and the like
                files = e.lines().filter_map(|l| l.trim().strip_prefix("error: ").and_then(|x| x.split(": ").next()).map(String::from)).filter(|f| !f.contains(' ')).collect::<Vec<_>>().join(", ");
            }
            let _ = git(&self.cfg, &["merge", "--abort"], &path);
            self.mq_drop_work(&folder, &path);
            let why = if files.is_empty() { format!("the merge failed: {}", one_line_q(&e)) } else { format!("merge conflict with the folder's current state in {}", files) };
            return self.mq_bounce(pid, qid, &why, true);
        }
        if there {
            self.mq_drop_work(&folder, &path);
            self.sub_mark_applied(pid, &sub, &json!({"at": now_ms(), "files": []}));
            let _ = git(&self.cfg, &["update-ref", "-d", &format!("refs/opendesk/queue/{}", qid)], &folder);
            self.mq_set(pid, qid, |i| {
                (i["state"], i["want"], i["work"]) = (json!("applied"), Value::Null, Value::Null);
                (i["appliedAt"], i["ended"], i["appliedBy"]) = (json!(now_ms()), json!(now_ms()), json!("vabrik (auto)"));
                i["note"] = json!("The folder has this already.");
            });
            return;
        }
        self.mq_set(pid, qid, |i| i["state"] = json!("testing"));
        // the project's tests, with the same runner as run_tests
        // (the owner's command, or the one that was found; not again on files it has seen: tested.rs)
        if let Some(res) = self.merged_tests(pid, &sub, &path) {
            // (the app closes: that says nothing about the work, and it is tested when the app is open again: recover_record)
            if res["stopped"] == json!(true) {
                return self.mq_drop_work(&folder, &path);
            }
            let pass = res["pass"] == json!(true);
            let summary = json!({"pass": pass, "exit": res["exit"], "ms": res["ms"], "timedOut": res["timedOut"], "before": res["before"], "output": crate::testrun::cap_output(str_of(&res, "output")).chars().take(4000).collect::<String>()});
            self.mq_set(pid, qid, |i| i["tests"] = summary);
            if !pass {
                self.mq_drop_work(&folder, &path);
                let how = if res["timedOut"] == json!(true) { "did not end in time".to_string() } else { format!("failed on the merged result (exit {})", res["exit"].as_i64().map_or("none".into(), |c| c.to_string())) };
                return self.mq_bounce(pid, qid, &format!("the project's tests {}", how), true);
            }
        }
        // hidden checks on the merged result
        if let Some(tid) = it["task"].as_str() {
            let accepted = rec["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(tid)).map(|t| t["holdout"]["required"] == json!(true) && t["holdout"]["accept"].is_object())).unwrap_or(false);
            if accepted {
                self.mq_set(pid, qid, |i| i["holdout"] = json!({"accepted": true}));
            }
            let req = rec["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(tid)).map(|t| t["holdout"]["required"] == json!(true) && t["holdout"]["accept"].is_null())).unwrap_or(false);
            let has = req && self.holdout_view(pid, tid).map(|v| v["checks"].is_string()).unwrap_or(false);
            if has {
                match self.holdout_run(pid, tid, &path, Some(&sub), "merge queue") {
                    Ok(run) => {
                        let h = json!({"passed": run["passed"], "total": run["total"], "ok": run["ok"]});
                        self.mq_set(pid, qid, |i| i["holdout"] = h);
                        if run["ok"] != json!(true) {
                            self.mq_drop_work(&folder, &path);
                            let k = run["total"].as_u64().unwrap_or(0).saturating_sub(run["passed"].as_u64().unwrap_or(0));
                            return self.mq_bounce(pid, qid, &format!("{} of {} hidden checks failed on the merged result", k, run["total"]), true);
                        }
                    }
                    Err(e) => {
                        self.mq_drop_work(&folder, &path);
                        return self.mq_bounce(pid, qid, &format!("the hidden checks did not run: {}", e), false);
                    }
                }
            }
        }
        // (what was signed off before it was sent back is done again: what is to happen with signed-off work goes on)
        self.mq_task_back(pid, qid, true);
        self.mq_set(pid, qid, |i| {
            i["state"] = json!("ready");
            i["ended"] = json!(now_ms());
        });
        let fix = it["pull"].is_string();
        self.emit(json!({"t": "notice", "sid": null, "level": "info", "text": format!("Finished work has passed and is ready{} ({}).", if fix { " for its pull request" } else { " to apply" }, qid)}));
        let want = self.mq_item(pid, qid).is_some_and(|i| i["want"] == json!(true));
        let piece = self.find_sub(&sub).map(|x| x.1).unwrap_or_default();
        if !fix && (want || self.mq_goes_in(pid, &piece)) {
            // (code goes in by itself only when somebody has judged it: judged.rs)
            let waits = self.lock().projects.recs.get(pid).filter(|_| !want).and_then(|r| r["subs"].as_array()?.iter().find(|s| s["id"] == json!(sub)).and_then(|s| crate::judged::waits(r, s)));
            match waits.map_or_else(|| self.mq_apply_as(pid, qid, if want { "owner" } else { "vabrik (auto)" }), Err) {
                Ok(_) => {}
                Err(e) if e.starts_with(crate::chain::REFUSED) && self.mq_again(pid, qid, want) => {}
                Err(e) => self.mq_set(pid, qid, |i| (i["note"], i["want"]) = (json!(format!("{}{}", STAYS, e)), Value::Null)),
            }
        }
        self.pulls_next(pid);
    }
    /// something was tested or signed off: what the project's setting does with it now (pulls.rs, pullfix.rs)
    pub(crate) fn pulls_next(self: &Arc<Self>, pid: &str) {
        self.pulls_auto(pid);
        self.pull_fixes_out(pid);
        self.finish_here(pid);
    }
    /// a repair went onto its pull request, or it did not
    pub(crate) fn mq_pushed(&self, pid: &str, qid: &str, err: Option<&str>) {
        let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
        if let (None, Some(w)) = (err, self.mq_item(pid, qid).and_then(|i| i["work"].as_str().map(PathBuf::from))) {
            self.mq_drop_work(&folder, &w);
        }
        self.mq_set(pid, qid, |i| match err {
            None => {
                i["state"] = json!("pushed");
                i["note"] = json!("It is on its pull request.");
            }
            Some(e) => i["pullNote"] = json!(e),
        });
    }
    /// what was merged on the host is in the folder now (Pull brought it): nothing of it waits for Apply any more
    pub(crate) fn mq_home(&self, pid: &str) {
        let l: Vec<(String, Value)> = self.lock().projects.recs.get(pid).map(|r| {
            let there: Vec<(&Value, &Value)> = r["pulls"].as_array().into_iter().flatten().filter(|p| p["state"] == json!("merged") && p["pulled"] == json!(true)).flat_map(|p| p["items"].as_array().into_iter().flatten().map(move |q| (q, &p["number"]))).collect();
            r["queue"]["items"].as_array().into_iter().flatten().filter(|i| i["state"] == json!("ready")).filter_map(|i| there.iter().find(|t| *t.0 == i["id"]).map(|t| (str_of(i, "id").to_string(), t.1.clone()))).collect()
        }).unwrap_or_default();
        let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
        for (q, n) in l {
            if let Some(w) = self.mq_item(pid, &q).and_then(|i| i["work"].as_str().map(PathBuf::from)) {
                self.mq_drop_work(&folder, &w);
            }
            self.mq_set(pid, &q, |i| {
                i["state"] = json!("applied");
                i["appliedAt"] = json!(now_ms());
                i["appliedBy"] = json!(n.as_u64().map_or("its pull request".to_string(), |n| format!("pull request #{}", n)));
            });
        }
    }

    /// It had been sent back once, and fits now: its task waits for nothing any more. `signed`: only one that was signed off by then
    fn mq_task_back(&self, pid: &str, qid: &str, signed: bool) {
        let Some(tid) = self.mq_item(pid, qid).and_then(|i| i["task"].as_str().map(String::from)) else { return };
        let _ = self.with_proj(pid, |r| {
            let sent_back = format!("merge queue {} bounced", qid);
            if let Some(t) = crate::board::task_mut(r, &tid).filter(|t| t["status"] == json!("blocked") && t["history"].as_array().is_some_and(|h| h.iter().rev().take(2).any(|h| h.to_string().contains(&sent_back)))) {
                match (t["signoff"].is_object(), signed) {
                    (true, _) => crate::board::set_status(t, "done", "vabrik", "it fits the folder now, and was signed off"),
                    (false, true) => {}
                    (false, false) => crate::board::set_status(t, "review", "vabrik", "it fits the folder now and went in"),
                }
            }
            Ok(())
        });
    }
    fn mq_drop_work(&self, folder: &Path, path: &Path) {
        let _ = git(&self.cfg, &["worktree", "remove", "--force", &path.to_string_lossy()], folder);
        let _ = std::fs::remove_dir_all(path);
    }

    /// back to the coder's task with the reason (blocked; a retry starts from this applied state); to the architect after
    /// two bounces. `count`: a real bounce (conflict, failing tests or checks), not a Vabrik error.
    fn mq_bounce(self: &Arc<Self>, pid: &str, qid: &str, why: &str, count: bool) {
        let it = self.mq_item(pid, qid).unwrap_or(json!({}));
        let tid = it["task"].as_str().map(String::from);
        let base = str_of(&it, "applied_state").to_string();
        let (mut bounces, mut was_done) = (0, false);
        if let Some(tid) = &tid {
            let _ = self.with_proj(pid, |r| {
                if let Some(t) = crate::board::task_mut(r, tid) {
                    if count {
                        bounces = t["queueBounces"].as_u64().unwrap_or(0) + 1;
                        t["queueBounces"] = json!(bounces);
                    }
                    if !base.is_empty() {
                        t["queueBase"] = json!(base);
                    }
                    was_done = t["status"] == json!("done");
                    if t["status"] != json!("refused") {
                        crate::board::set_status(t, "blocked", "vabrik", &format!("merge queue {} bounced: {}", qid, why));
                    }
                }
                Ok(())
            });
        }
        // the item shows bounced only once its task is back, and after the second bounce once the architect has the
        // escalation (a reader never sees one without the other)
        let parent = self.find_sub(str_of(&it, "sub")).map(|(_, s)| str_of(&s, "parent").to_string()).unwrap_or_default();
        let mut eid = None;
        if count && bounces >= BOUNCES_TO_ARCHITECT {
            let e = self.new_escalation(pid, None, &parent, "other", &format!("The merge queue bounced {} {} times; last: {}. Re-plan the task or give the coder new instructions.", tid.clone().unwrap_or_default(), bounces, why), "vabrik", false, "none", it["sub"].as_str(), None);
            if let Some(t) = &tid {
                self.board_escalation(pid, &[t.clone()], &e, "other");
            }
            eid = Some(e);
        }
        self.mq_set(pid, qid, |i| {
            i["want"] = Value::Null;
            i["state"] = json!("bounced");
            i["reason"] = json!(why);
            i["ended"] = json!(now_ms());
            if let Some(e) = &eid {
                i["escalation"] = json!(e);
            }
        });
        // (the architect has read the report and called it done, or its turn is over: without a word nobody would go on. Whoever pressed Apply is
        // told there, and may only have a file of their own in the way)
        if was_done || it["want"] != json!(true) && !crate::queue::at_work(&self.lock(), &parent) {
            let next = match (&tid, bounces >= BOUNCES_TO_ARCHITECT) {
                (Some(t), false) => format!("Its task {} is blocked. To have it fitted in, delegate to the {} with board_id \"{}\": it begins with what the folder holds now.", t, str_of(&it, "role"), t),
                (Some(t), true) => format!("Its task {} is blocked, and that was the {}. time. Plan it anew, or give the {} other instructions.", t, bounces, str_of(&it, "role")),
                _ => String::new(),
            };
            self.team_news(pid, &parent, &format!("The work of {} did not go into the folder ({}): {}. {}", str_of(&it, "sub"), qid, why, next));
        }
        self.emit(json!({"t": "notice", "sid": parent, "level": "warn", "text": format!("Merge queue: {} ({}) {}: {}", qid, str_of(&it, "sub"), if tid.is_some() { "bounced back to its task" } else { "does not go into the folder" }, why)}));
    }

    /// the owner's Apply on a queue item (or a sub-agent's Apply that goes through its item)
    pub fn mq_apply(self: &Arc<Self>, pid: &str, qid: &str) -> Result<Value, String> {
        let it = self.mq_item(pid, qid).ok_or("No such queue item.")?;
        self.sub_apply(str_of(&it, "sub"))
    }

    /// copy a green item's merged result into the folder (the chain checks: refused when a folder file changed since the
    /// applied state was taken); the other green items go back into the queue
    pub(crate) fn mq_apply_as(self: &Arc<Self>, pid: &str, qid: &str, by: &str) -> Result<Value, String> {
        let it = self.mq_item(pid, qid).ok_or("No such queue item.")?;
        if it["pull"].is_string() {
            return Err("This work repairs a pull request: it goes onto that one once the architect signed it off, and into your folder when that is merged.".into());
        }
        let sub = str_of(&it, "sub").to_string();
        let (_, s) = self.find_sub(&sub)?;
        if let Some(e) = self.apply_lock(pid, &s) {
            return Err(e);
        }
        if it["state"] != json!("ready") {
            return Err(format!("{} is {}, not ready to apply.", qid, str_of(&it, "state")));
        }
        let folder = self.lock().projects.recs.get(pid).map(|r| str_of(r, "folder").to_string()).unwrap_or_default();
        let mut r = json!({"cwd": folder, "state": "done", "applied": s["applied"], "result": {"ok": true, "work": it["work"], "root": it["applied_state"]}});
        let applied = match chain_apply_record(&self.cfg, &mut r) {
            // (merged onto the folder it changes nothing: all of it is there)
            Err(e) if e == NOTHING => json!({"at": now_ms(), "files": []}),
            a => a?,
        };
        self.sub_mark_applied(pid, &sub, &applied);
        let work = PathBuf::from(str_of(&it, "work"));
        self.mq_drop_work(Path::new(&folder), &work);
        let _ = git(&self.cfg, &["update-ref", "-d", &format!("refs/opendesk/queue/{}", qid)], Path::new(&folder));
        let by2 = by.to_string();
        self.mq_set(pid, qid, |i| {
            i["state"] = json!("applied");
            i["appliedAt"] = json!(now_ms());
            i["appliedBy"] = json!(by2);
            (i["want"], i["note"]) = (Value::Null, Value::Null);
        });
        self.mq_task_back(pid, qid, false);
        // the other green items were merged onto a state that is no longer the folder's: back into the queue
        let others: Vec<(String, String)> = self.lock().projects.recs.get(pid).and_then(|r| r["queue"]["items"].as_array().map(|a| a.iter().filter(|i| i["state"] == json!("ready") && i["pull"].is_null()).map(|i| (str_of(i, "id").to_string(), str_of(i, "work").to_string())).collect())).unwrap_or_default();
        for (o, w) in others {
            self.mq_drop_work(Path::new(&folder), Path::new(&w));
            let q2 = qid.to_string();
            self.mq_set(pid, &o, |i| {
                i["state"] = json!("queued");
                i["applied_state"] = Value::Null;
                i["work"] = Value::Null;
                i["note"] = json!(format!("re-queued: {} was applied first", q2));
            });
        }
        self.mq_kick(pid);
        Ok(json!({"ok": true, "applied": applied, "item": qid}))
    }

    /// sub_apply's queue step: wait while the item is being merged or tested, then apply its merged result
    pub(crate) fn mq_sub_apply(self: &Arc<Self>, pid: &str, sub: &str) -> Option<Result<Value, String>> {
        let it = self.mq_item_for_sub(pid, sub)?;
        let qid = str_of(&it, "id").to_string();
        let limit = self.lock().projects.recs.get(pid).and_then(crate::testrun::test_conf).map(|(_, s)| s).unwrap_or(60) * 2000 + 120_000;
        let end = now_ms() + limit;
        // (`want` stands until it is in, or it is known why not)
        let settle = || {
            while now_ms() < end && self.mq_item(pid, &qid).is_some_and(|i| ACTIVE.contains(&str_of(&i, "state")) || i["want"] == json!(true)) {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        };
        settle();
        // (a person's own press is always good for another try)
        self.mq_set(pid, &qid, |i| i["again"] = json!(0));
        let mut again = false;
        let mut it = self.mq_item(pid, &qid)?;
        // (it did not fit, and the owner has changed the folder since: it may fit now)
        if it["state"] == json!("bounced") && self.mq_moved(pid, &it) && self.mq_again(pid, &qid, true) {
            again = true;
            settle();
            it = self.mq_item(pid, &qid)?;
        }
        if it["state"] == json!("ready") {
            match self.mq_apply_as(pid, &qid, "owner") {
                // (the folder changed since: fitted in and tested once more, and then it goes in without a second press)
                Err(e) if e.starts_with(crate::chain::REFUSED) && self.mq_again(pid, &qid, true) => again = true,
                r => return Some(r),
            }
            settle();
            it = self.mq_item(pid, &qid)?;
        }
        Some(match str_of(&it, "state") {
            "applied" if again => Ok(json!({"ok": true, "item": qid})),
            "ready" => Err(format!("{}{}", crate::chain::REFUSED, str_of(&it, "note").trim_start_matches(STAYS).trim_start_matches(crate::chain::REFUSED))),
            "bounced" => Err(format!("{}this work was sent back ({}): {}", crate::chain::REFUSED, qid, str_of(&it, "reason"))),
            "applied" => Err(format!("This work was already applied ({}).", local_datetime_string(it["appliedAt"].as_u64().unwrap_or(0)))),
            "discarded" => return None,
            st if ACTIVE.contains(&st) => Err(format!("This work is still being tested ({}). Try again in a moment.", qid)),
            st => Err(format!("Queue item {} is {}.", qid, st)),
        })
    }

    /// the owner's queue setting: "click" (each green item waits for Apply), "auto" (applied when green) or "chat" (as the chat's mode has it)
    pub fn project_queue_mode(self: &Arc<Self>, pid: &str, mode: &str) -> Result<Value, String> {
        let (mode, by) = match mode {
            "chat" => ("click", Value::Null),
            m if MODES.contains(&m) => (m, json!("owner")),
            _ => return Err("The queue mode is chat, click or auto.".into()),
        };
        self.with_proj(pid, |r| {
            if !r["queue"].is_object() {
                r["queue"] = json!({"mode": "click", "items": []});
            }
            (r["queue"]["mode"], r["queue"]["by"]) = (json!(mode), by);
            Ok(())
        })?;
        // switching to auto applies what is already green
        self.mq_auto_next(pid);
        self.project_get(pid)
    }

    /// how finished work goes in, as one choice of the owner's, on every device: with a commit of its own (only where there is no
    /// repository host), or as `project_queue_mode` has it
    pub fn project_way(self: &Arc<Self>, pid: &str, to: &str) -> Result<Value, String> {
        if to == "commit" {
            // (with a host the same word would mean that pull requests are merged by themselves: that is chosen under its own name)
            let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
            if self.pull_remote(&folder).is_some() {
                return Err("This folder has a repository host: choose there what happens by itself.".into());
            }
            self.pulls_level_set(pid, "all", true)?;
            return self.project_queue_mode(pid, "chat");
        }
        if self.lock().projects.recs.get(pid).is_some_and(commits) {
            self.pulls_level_set(pid, "press", true)?;
        }
        self.project_queue_mode(pid, to)
    }

    /// what is green and needs nobody any more goes in where the owner has set that
    pub(crate) fn mq_auto_next(self: &Arc<Self>, pid: &str) {
        let ready: Vec<(String, Value)> = {
            let c = self.lock();
            let Some(r) = c.projects.recs.get(pid).filter(|r| way(r) != Way::Click) else { return };
            let sub = |i: &Value| r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == i["sub"]));
            let l = r["queue"]["items"].as_array().into_iter().flatten().filter(|i| i["state"] == json!("ready") && i["pull"].is_null() && sub(i).is_none_or(|s| crate::judged::waits(r, s).is_none()));
            l.map(|i| (str_of(i, "id").to_string(), sub(i).cloned().unwrap_or_default())).collect()
        };
        let next = ready.into_iter().find(|(_, s)| self.mq_goes_in(pid, s)).map(|x| x.0);
        // (the others go round once more after it: they were merged onto a state that is no longer the folder's)
        if let Some(q) = next {
            if let Err(e) = self.mq_apply_as(pid, &q, "vabrik (auto)")
                && !(e.starts_with(crate::chain::REFUSED) && self.mq_again(pid, &q, false))
            {
                self.mq_set(pid, &q, |i| i["note"] = json!(format!("{}{}", STAYS, e)));
            }
        }
    }

    /// a discarded branch leaves the queue (its merged copy goes)
    pub(crate) fn mq_discard_sub(self: &Arc<Self>, pid: &str, sub: &str) {
        let Some(it) = self.mq_item_for_sub(pid, sub) else { return };
        if matches!(str_of(&it, "state"), "applied" | "discarded") {
            return;
        }
        let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
        if let Some(w) = it["work"].as_str() {
            self.mq_drop_work(&folder, Path::new(w));
        }
        let _ = git(&self.cfg, &["update-ref", "-d", &format!("refs/opendesk/queue/{}", str_of(&it, "id"))], &folder);
        self.mq_set(pid, str_of(&it, "id"), |i| {
            i["state"] = json!("discarded");
            i["ended"] = json!(now_ms());
        });
    }

    /// the owner puts a bounced item back into the queue (the folder's state is taken again)
    pub fn mq_requeue(self: &Arc<Self>, pid: &str, qid: &str) -> Result<Value, String> {
        let it = self.mq_item(pid, qid).ok_or("No such queue item.")?;
        if !matches!(str_of(&it, "state"), "bounced" | "discarded") {
            return Err(format!("{} is {}.", qid, str_of(&it, "state")));
        }
        self.mq_set(pid, qid, |i| {
            i["state"] = json!("queued");
            i["applied_state"] = Value::Null;
            (i["pullTried"], i["again"], i["want"]) = (Value::Null, Value::Null, Value::Null);
            i["note"] = json!("re-queued by the owner");
            i["reason"] = Value::Null;
            i["holdout"] = Value::Null;
            i["tests"] = Value::Null;
        });
        // (something was put right that is in no file of the project: what failed before is run again)
        crate::tested::forget_failed();
        self.mq_kick(pid);
        self.project_get(pid)
    }
}

fn one_line_q(s: &str) -> String {
    crate::projects::one_line(s, 300)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved::tests::*;

    fn send(be: &crate::core::Backend, sub: &str) -> Value {
        let s = be.find_sub(sub).unwrap().1;
        be.mq_enqueue(pid(), &s).unwrap();
        let q = str_of(&be.mq_item_for_sub(pid(), sub).unwrap(), "id").to_string();
        assert!(until(|| be.mq_item(pid(), &q).is_some_and(|i| !matches!(str_of(&i, "state"), "queued" | "merging" | "testing"))), "{:?}", be.mq_item(pid(), &q));
        be.mq_item(pid(), &q).unwrap()
    }
    /// a folder with a repository begun inside it (no commit yet), and work that is in the folder already
    #[test]
    fn work_goes_through_the_queue_whatever_lies_in_the_folder() {
        let (cfg, d, repo) = place("queue");
        let be = team(cfg, &repo);
        std::fs::create_dir_all(repo.join("inner")).unwrap();
        std::fs::write(repo.join("inner").join("x.txt"), "x\n").unwrap();
        git(&be.cfg, &["init", "-q"], &repo.join("inner")).unwrap();
        worker(&be, &repo, "sub-1", &[("b.txt", "b\n")]);
        let i = send(&be, "sub-1");
        assert_eq!(i["state"], json!("ready"), "{}", i);
        // somebody did the very same by hand
        std::fs::write(repo.join("a.txt"), "two\n").unwrap();
        worker(&be, &repo, "sub-2", &[("a.txt", "two\n")]);
        let i = send(&be, "sub-2");
        assert!(i["state"] == json!("applied") && str_of(&i, "note").contains("already"), "{}", i);
        assert!(be.find_sub("sub-2").unwrap().1["applied"].is_object());
        let _ = std::fs::remove_dir_all(&d);
    }
    /// signed off, and then it did not fit: the board says so, and it is done again once it fits
    #[test]
    fn signed_off_work_that_does_not_fit_is_not_done() {
        let (cfg, d, repo) = place("bounce");
        let be = team(cfg, &repo);
        be.with_proj(pid(), |r| { r["board"] = json!([{"id": "t-1", "title": "Two", "status": "done", "signoff": {"at": 1}, "history": [], "subs": ["sub-1"]}]); Ok(()) }).unwrap();
        worker(&be, &repo, "sub-1", &[("a.txt", "two\n")]);
        be.sub_update(pid(), "sub-1", |s| s["board"] = json!("t-1"));
        std::fs::write(repo.join("a.txt"), "three\n").unwrap();
        let i = send(&be, "sub-1");
        assert_eq!((&i["state"], &rec(&be)["board"][0]["status"]), (&json!("bounced"), &json!("blocked")), "{}", i);
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        be.mq_requeue(pid(), str_of(&i, "id")).unwrap();
        assert!(until(|| be.mq_item(pid(), str_of(&i, "id")).unwrap()["state"] == json!("ready")));
        assert_eq!(rec(&be)["board"][0]["status"], json!("done"));
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_repair_that_was_on_its_way_goes_again() {
        let it = |note: Value| json!({"queue": {"items": [{"id": "q-1", "state": "ready", "pull": "pr-1", "pullTried": true, "pullNote": note}]}});
        let mut r = it(Value::Null);
        assert!(recover_record(&mut r) && r["queue"]["items"][0]["pullTried"] == json!(false));
        // (one that was refused said why, and waits for the owner)
        let mut r = it(json!("Nothing was pushed"));
        assert!(!recover_record(&mut r) && r["queue"]["items"][0]["pullTried"] == json!(true));
    }
}
