// A project is deleted: by its owner, with a button and a question that says what goes and what stays; no model has a way to do it
// (asked for on 31 Dec 2026: there was none for the owner either, on the PC as little as on the phone).
//
// What Vabrik keeps about it goes for good: its chats, its team with what each of them did, its brief and board, its weaves, what was
// planned for later, and the copies its team worked in. The folder is not touched. Finished work that is not in the folder yet is on
// branches of the folder's own Git, and stays there.
//
// The project is off every screen at once. The copies go behind it, once the last of its models has let go of them; what is still to
// go is noted in gone.json, so it goes on after a restart.
use crate::chain::git;
use crate::core::{close_live, LiveKind, Shared};
use crate::projects::at_work;
use crate::util::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn list(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}
fn many(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {}", one) } else { format!("{} {}s", n, one) }
}
/// the question. `chats`, `timed`: how many of them there are
fn words(rec: &Value, chats: usize, timed: usize, busy: bool) -> String {
    let goes: Vec<String> = [(chats, "chat"), (list(&rec["roster"]).len(), "role"), (list(&rec["pages"]).len(), "weave"), (timed, "schedule")].iter().filter(|x| x.0 > 0).map(|x| many(x.0, x.1)).collect();
    let mut t = format!("Delete the project \"{}\"? It cannot be brought back.\n\n", str_of(rec, "name"));
    if busy {
        t += "It is at work right now, and that stops.\n\n";
    }
    if !goes.is_empty() {
        t += &format!("What goes: {}.\n\n", goes.join(", "));
    }
    t += &format!("What stays: the folder {} with all its files.", str_of(rec, "folder"));
    match crate::phonework::waiting_work(rec) {
        0 => {}
        1 => t += " One finished piece of work is not in it yet: it stays in the folder's Git, on a branch.",
        n => t += &format!(" {} finished pieces of work are not in it yet: they stay in the folder's Git, on branches.", n),
    }
    match list(&rec["cloud"]["runs"]).iter().filter(|r| r["state"] == json!("runs")).count() {
        0 => {}
        n => t += &format!(" {} still runs in the cloud: it goes on there, and you find it on claude.ai.", many(n, "task")),
    }
    t
}

impl Shared {
    fn gone_file(&self) -> PathBuf {
        self.cfg.state_dir.join("gone.json")
    }
    fn gone_note(&self, f: impl FnOnce(&mut Vec<Value>)) {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut l = read_json(&self.gone_file()).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        f(&mut l);
        if l.is_empty() {
            crate::store::remove(&self.gone_file());
        } else {
            let _ = crate::store::save_state(&self.gone_file(), &json!(l));
        }
    }
    fn gone_chats(&self, pid: &str, rec: &Value) -> BTreeSet<String> {
        // (also one that nobody has written in yet)
        let empty = list(&rec["sessions"]).iter().map(js_string).filter(|s| self.row_of(s).is_some());
        empty.chain(self.gone_rows(pid)).collect()
    }
    fn gone_rows(&self, pid: &str) -> Vec<String> {
        self.list_sessions().iter().filter(|r| r["project"] == json!(pid)).map(|r| str_of(r, "id").to_string()).collect()
    }
    fn gone_timed(&self, pid: &str, chats: &BTreeSet<String>) -> Vec<String> {
        let v = self.timed_view(None);
        list(&v["list"]).iter().filter(|x| x["to"]["pid"] == json!(pid) || x["to"]["chat"].as_str().is_some_and(|c| chats.contains(c))).map(|x| str_of(x, "id").to_string()).collect()
    }
    fn gone_lids(&self, pid: &str) -> Vec<u64> {
        let of = |k: &LiveKind| match k {
            LiveKind::Orch { pid } | LiveKind::Disp { pid, .. } | LiveKind::Sub { pid, .. } => pid.clone(),
            _ => String::new(),
        };
        self.lock().lives.iter().filter(|(_, l)| of(&l.kind) == pid).map(|x| *x.0).collect()
    }
    /// the question before it: {ask, mark}. `mark` stands for what the question named: a yes holds for that and nothing more
    pub fn project_gone_ask(&self, pid: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().filter(|_| pid != crate::chats::PLAIN).ok_or("That project is not there any more.")?;
        let chats = self.gone_chats(pid, &rec);
        let timed = self.gone_timed(pid, &chats);
        let busy = list(&rec["subs"]).iter().any(at_work) || self.lock().lives.values().any(|l| l.streaming && matches!(&l.kind, LiveKind::Orch { pid: p } | LiveKind::Disp { pid: p, .. } if p == pid));
        let ask = words(&rec, self.gone_rows(pid).len(), timed.len(), busy);
        Ok(json!({"mark": crate::egress::sha256_hex(ask.as_bytes()), "ask": ask, "name": rec["name"]}))
    }
    /// the owner said yes to the question with this mark
    pub fn project_gone(self: &Arc<Self>, pid: &str, mark: &str) -> Result<Value, String> {
        let now = self.project_gone_ask(pid)?;
        if str_of(&now, "mark") != mark {
            return Ok(now);
        }
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("That project is not there any more.")?;
        let chats = self.gone_chats(pid, &rec);
        // (written down first: whatever ends Vabrik from here on, the rest goes after the next start)
        self.gone_note(|l| l.push(json!({"pid": pid, "folder": rec["folder"], "at": now_ms()})));
        for t in self.gone_timed(pid, &chats) {
            let _ = self.timed_drop(&t);
        }
        // everything of it stops: whoever is at work, what waits for its turn, and the programs that were left running
        let who: BTreeSet<String> = chats.iter().cloned().chain(list(&rec["subs"]).iter().map(|s| str_of(s, "parent").to_string())).filter(|s| !s.is_empty()).collect();
        for s in &who {
            self.stop_subs_of(s);
        }
        self.pause_programs(pid);
        for s in &chats {
            let _ = self.session_delete(s, true);
        }
        for s in list(&rec["subs"]).iter().filter_map(|s| s["sid"].as_str()) {
            self.points_drop(s);
            self.seen_drop(s);
        }
        self.project_delete(pid)?;
        let (me, p, folder) = (self.clone(), pid.to_string(), PathBuf::from(str_of(&rec, "folder")));
        std::thread::spawn(move || me.gone_rest(&p, &folder));
        Ok(json!({"ok": true, "gone": pid, "name": rec["name"]}))
    }
    /// what is left of it on the disk, once its models have ended
    fn gone_rest(self: &Arc<Self>, pid: &str, folder: &Path) {
        if !crate::projects::project_id_ok(pid) || self.lock().projects.recs.contains_key(pid) {
            return;
        }
        // (each is given the time to put what it wrote on its branch)
        let end = now_ms() + 30_000;
        while !self.gone_lids(pid).is_empty() && now_ms() < end {
            std::thread::sleep(Duration::from_millis(100));
        }
        for lid in self.gone_lids(pid) {
            close_live(&mut self.lock(), lid);
        }
        let top = self.cfg.state_dir.join("worktrees").join(pid);
        let (mut left, mut stuck) = (0, 0);
        for e in std::fs::read_dir(&top).into_iter().flatten().flatten() {
            let p = e.path();
            if !p.is_dir() {
                let _ = std::fs::remove_file(&p);
                continue;
            }
            let on = git(&self.cfg, &["symbolic-ref", "--short", "-q", "HEAD"], &p).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
            // (a judge's or a tester's copy is on no branch: nothing in it is anybody's work)
            let work = p.join(".git").exists() && on.starts_with("od/");
            if work && self.copy_commit(&p, "Work of a deleted project").is_err() && !self.all_on_branch(folder, &p, &on) {
                left += 1;
                dlog(&format!("gone: {} keeps work that is on no branch; it stays", p.display()));
                continue;
            }
            for i in 0..20 {
                if self.copy_remove(pid, folder, &p) {
                    break;
                }
                if i == 19 {
                    (left, stuck) = (left + 1, stuck + 1);
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        if left == 0 {
            let _ = std::fs::remove_dir(&top);
        }
        let _ = std::fs::remove_dir_all(self.cfg.state_dir.join("resume").join(pid));
        // (what the makers' own programs keep of its roles' and helpers' work goes with it: listen.rs)
        let subs = self.cfg.sessions_dir.join("subs").join(pid);
        let of: Vec<Value> = std::fs::read_dir(&subs).into_iter().flatten().flatten().filter_map(|e| std::fs::read(e.path()).ok()).flat_map(|b| crate::listen::numbers(&String::from_utf8_lossy(&b))).collect();
        crate::listen::forget(&self.cfg, &of);
        let _ = std::fs::remove_dir_all(&subs);
        // (its timeline and the list of what it sent: whoever was at work wrote into them to the end)
        let own = format!("{}.", pid);
        for e in std::fs::read_dir(self.cfg.state_dir.join("projects")).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&own)) {
            let _ = std::fs::remove_file(e.path());
        }
        // (a copy that another program still holds goes after the next start)
        if stuck == 0 {
            self.gone_note(|l| l.retain(|x| x["pid"] != json!(pid)));
        }
    }
    /// after the start: a deleted project of which something was left when Vabrik was closed
    pub(crate) fn gone_at_start(self: &Arc<Self>) {
        let l = read_json(&self.gone_file()).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        for x in l {
            let pid = str_of(&x, "pid").to_string();
            if self.lock().projects.recs.contains_key(&pid) || !crate::projects::project_id_ok(&pid) {
                // (it was cut off before the project itself went: the owner still sees it, and can press again)
                self.gone_note(|l| l.retain(|y| y["pid"] != x["pid"]));
            } else {
                self.gone_rest(&pid, Path::new(str_of(&x, "folder")));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_question_says_what_goes_and_what_stays() {
        let rec = json!({"name": "Lamp", "folder": "D:\\made\\Lamp", "roster": [{"name": "coder"}, {"name": "judge"}], "pages": []});
        let t = words(&rec, 1, 0, false);
        assert!(t.starts_with("Delete the project \"Lamp\"? It cannot be brought back.") && t.contains("What goes: 1 chat, 2 roles.") && t.ends_with("What stays: the folder D:\\made\\Lamp with all its files."), "{}", t);
        assert!(!t.contains("at work") && words(&rec, 1, 0, true).contains("It is at work right now, and that stops."));
        let t = words(&json!({"name": "Lamp", "folder": "x", "cloud": {"runs": [{"state": "runs"}, {"state": "done"}]}}), 0, 0, false);
        assert!(!t.contains("What goes") && t.contains("1 task still runs in the cloud"), "{}", t);
    }
}
