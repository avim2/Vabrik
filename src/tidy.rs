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

impl Shared {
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
        let me = self.clone();
        std::thread::spawn(move || {
            // (not in the way of the start)
            if !me.cfg.test_mode {
                std::thread::sleep(std::time::Duration::from_secs(60));
            }
            me.gone_at_start();
            me.looks_clear();
            let l: Vec<(String, String)> = me.lock().projects.recs.values().map(|r| (str_of(r, "id").to_string(), str_of(r, "name").to_string())).collect();
            for (pid, name) in l {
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
