// The copies a project's team worked in. Each piece of work gets one, and when it was in the folder the copy stayed: 24 of them with
// 4.3 GB after the owner's first long run (29 Dec 2026), almost all of it things the builds had made. A copy goes once its work is in the
// folder and its task signed off, or a day later. The branch stays, so the change can still be looked at. A copy that holds anything that
// is not on its branch is left alone.
use crate::chain::git;
use crate::core::Shared;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const DAY: u64 = 24 * 60 * 60 * 1000;

/// is this piece through with its copy? `tasks`: those that were just signed off
fn through(s: &Value, tasks: &[String], now: u64) -> bool {
    let w = &s["worktree"];
    s["applied"].is_object()
        && w.is_object()
        && w["discarded"] != json!(true)
        && (tasks.iter().any(|t| s["board"] == json!(t)) || s["applied"]["at"].as_u64().or(s["ended"].as_u64()).is_some_and(|a| now.saturating_sub(a) > DAY))
}

/// the copies that Vabrik made for a moment (to put work together, to test it, for a pull request) and could not take away, because it ended in
/// the middle. `before`: when this one started. What a piece in the queue still needs (`rec`) stays
fn crumbs(top: &Path, rec: &Value, before: std::time::SystemTime) -> Vec<PathBuf> {
    let kept: Vec<&str> = rec["queue"]["items"].as_array().into_iter().flatten().filter_map(|i| i["work"].as_str()).collect();
    let ours = |n: &str| ["before-", "pr-q-", "fix-"].iter().any(|k| n.starts_with(k)) || n.strip_prefix("q-").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    let old = |p: &Path| std::fs::symlink_metadata(p).and_then(|m| m.created().or(m.modified())).is_ok_and(|t| t < before);
    std::fs::read_dir(top).into_iter().flatten().flatten().filter(|e| ours(&e.file_name().to_string_lossy())).map(|e| e.path()).filter(|p| old(p) && !kept.iter().any(|k| same_path(Path::new(k), p))).collect()
}
/// what the tests of a project built is built again when nothing was tested there for a week: when was that?
fn built(d: &Path) -> Option<std::time::SystemTime> {
    let each = |p: &Path| std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let l = each(d);
    l.iter().flat_map(|p| each(p)).chain(l.iter().cloned()).chain([d.to_path_buf()]).filter_map(|p| std::fs::metadata(p).ok()?.modified().ok()).max()
}

impl Shared {
    fn crumbs_clear(&self, pid: &str, before: std::time::SystemTime) {
        let Some(rec) = self.lock().projects.recs.get(pid).cloned() else { return };
        let top = self.cfg.state_dir.join("worktrees").join(pid);
        for p in crumbs(&top, &rec, before) {
            if p.is_dir() { drop(self.copy_remove(pid, Path::new(str_of(&rec, "folder")), &p)) } else { drop(std::fs::remove_file(&p)) }
        }
        let b = top.join("_built");
        if built(&b).is_some_and(|t| t.elapsed().is_ok_and(|e| e.as_millis() as u64 > 7 * DAY)) {
            let _ = std::fs::remove_dir_all(&b);
        }
    }
    /// the copies of a project that nothing needs any more; how many went
    pub(crate) fn copies_clear(self: &Arc<Self>, pid: &str, tasks: &[String]) -> usize {
        let (folder, l): (PathBuf, Vec<Value>) = {
            let c = self.lock();
            let Some(r) = c.projects.recs.get(pid) else { return 0 };
            let now = now_ms();
            let l = r["subs"].as_array().into_iter().flatten().filter(|s| through(s, tasks, now) && !c.projects.sub_lids.contains_key(str_of(s, "id"))).cloned().collect();
            (PathBuf::from(str_of(r, "folder")), l)
        };
        let top = self.cfg.state_dir.join("worktrees").join(pid);
        let mut n = 0;
        for s in l {
            let p = PathBuf::from(str_of(&s["worktree"], "path"));
            if !p.is_dir() || same_path(&p, &top) || !inside(&p, &top) {
                continue;
            }
            // (one that began to go and could not, because a program still held a file of it)
            let again = s["worktree"]["cleared"] == json!(true);
            if !again && !self.all_on_branch(&folder, &p, str_of(&s["worktree"], "branch")) {
                continue;
            }
            self.sub_update(pid, str_of(&s, "id"), |x| x["worktree"]["cleared"] = json!(true));
            n += usize::from(self.copy_remove(pid, &folder, &p));
        }
        if n > 0 {
            dlog(&format!("copies: {} of {} went, their work is in the folder", n, pid));
        }
        n
    }
    /// a copy goes, from the disk and from git's list; is it gone? (never through a link in it: only the link itself goes)
    pub(crate) fn copy_remove(&self, pid: &str, folder: &Path, p: &Path) -> bool {
        let top = self.cfg.state_dir.join("worktrees").join(pid);
        if same_path(p, &top) || !inside(p, &top) {
            return false;
        }
        let _ = std::fs::remove_dir_all(p);
        let _ = git(&self.cfg, &["worktree", "prune"], folder);
        !p.exists()
    }
    /// is everything in this copy on its branch? (what .gitignore names is not asked about: a build makes it again)
    pub(crate) fn all_on_branch(&self, folder: &Path, p: &Path, branch: &str) -> bool {
        let one = |a: &[&str], d: &Path| git(&self.cfg, a, d).ok().map(|o| String::from_utf8_lossy(&o).trim().to_string());
        let tip = one(&["rev-parse", "--verify", &format!("refs/heads/{}^{{commit}}", branch)], folder);
        !branch.is_empty() && p.join(".git").exists() && tip.is_some_and(|t| !t.is_empty() && one(&["rev-parse", "HEAD"], p) == Some(t)) && one(&["status", "--porcelain", "--untracked-files=all"], p).as_deref() == Some("")
    }
    /// the copies of judges that were at work when the app was closed (judged.rs)
    fn looks_clear(self: &Arc<Self>) {
        let l: Vec<(String, PathBuf, String, PathBuf)> = {
            let c = self.lock();
            let of = |r: &Value| r["subs"].as_array().into_iter().flatten().filter(|s| !c.projects.sub_lids.contains_key(str_of(s, "id"))).filter_map(|s| Some((str_of(r, "id").to_string(), PathBuf::from(str_of(r, "folder")), str_of(s, "id").to_string(), PathBuf::from(s["look"]["path"].as_str()?)))).collect::<Vec<_>>();
            c.projects.recs.values().flat_map(of).collect()
        };
        for (pid, folder, id, p) in l {
            // (only one that ended: one that waits for its turn has no copy yet)
            if self.find_sub(&id).is_ok_and(|(_, s)| !matches!(str_of(&s, "status"), "queued" | "working")) {
                self.look_end(&pid, &id, &folder, &p);
            }
        }
    }
    /// after the start: what was left lying from before
    pub(crate) fn copies_at_start(self: &Arc<Self>) {
        let (me, began) = (self.clone(), std::time::SystemTime::now());
        std::thread::spawn(move || {
            // (not in the way of the start)
            if !me.cfg.test_mode {
                std::thread::sleep(std::time::Duration::from_secs(60));
            }
            me.gone_at_start();
            me.looks_clear();
            let l: Vec<(String, String)> = me.lock().projects.recs.values().map(|r| (str_of(r, "id").to_string(), str_of(r, "name").to_string())).collect();
            for (pid, name) in l {
                me.crumbs_clear(&pid, began);
                let n = me.copies_clear(&pid, &[]);
                if n > 0 {
                    me.emit(json!({"t": "notice", "sid": null, "level": "info", "text": format!("Cleared {} finished work {} of \"{}\". The work is in its folder, and each change is still on its branch.", n, if n == 1 { "copy" } else { "copies" }, name)}));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// what a crash left goes at the next start; a worker's copy, what the queue still needs and what is of now stay
    #[test]
    fn what_was_made_for_a_moment_goes() {
        let top = std::env::temp_dir().join(format!("vb-crumbs-{}", rand_hex(4)));
        for n in ["q-3-ab", "q-4-cd", "before-0a0b", "pr-q-3-ef", "fix-pr-1-aa", "sub-0123456789", "_built", "queue-of-mine"] {
            std::fs::create_dir_all(top.join(n)).unwrap();
        }
        std::fs::write(top.join("pr-q-3-ef.patch"), "x").unwrap();
        let rec = json!({"queue": {"items": [{"id": "q-4", "state": "ready", "work": top.join("q-4-cd").to_string_lossy()}, {"id": "q-3", "work": null}]}});
        let hour = std::time::Duration::from_secs(3600);
        let mut l: Vec<String> = crumbs(&top, &rec, std::time::SystemTime::now() + hour).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        l.sort();
        assert_eq!(l, ["before-0a0b", "fix-pr-1-aa", "pr-q-3-ef", "pr-q-3-ef.patch", "q-3-ab"]);
        assert!(crumbs(&top, &rec, std::time::SystemTime::now() - hour).is_empty());
        let _ = std::fs::remove_dir_all(top);
    }
    #[test]
    fn only_a_copy_whose_work_is_in_the_folder_goes() {
        let s = |applied: Value, more: Value| json!({"board": "t-1", "applied": applied, "ended": 5, "worktree": more});
        let w = json!({"path": "x", "branch": "od/x"});
        let (now, old) = (10 * DAY, json!({"at": 8 * DAY}));
        assert!(through(&s(old.clone(), w.clone()), &[], now) && through(&s(json!({"at": now}), w.clone()), &["t-1".into()], now));
        assert!(!through(&s(json!({"at": now}), w.clone()), &[], now) && !through(&s(json!({"at": now}), w.clone()), &["t-2".into()], now));
        assert!(!through(&s(Value::Null, w), &["t-1".into()], now) && !through(&s(old.clone(), Value::Null), &[], now) && !through(&s(old, json!({"discarded": true})), &["t-1".into()], now));
    }
}
