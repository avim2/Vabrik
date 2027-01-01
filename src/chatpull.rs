// A pull request of a chat without a project (28 Dec: "automatic version controlling and merging in PRs should be handled ... but
// the control should be there"). The folder's panel has the buttons (src/ui/placeui.rs), phone and terminal the same on their page.
// Projects have a team, a queue and a sign-off for this (pullfix.rs); a chat has the owner, one model and one folder:
//
//   open     what is committed here and not on the host's main branch goes up on a branch of its own. Commits made on the main
//            branch are taken along to a new branch, and the folder stays on that until it is merged.
//   repair   the chat itself is told what failed, what was asked for, or where both sides changed the same lines. What it changes is
//            tested, looked through and committed, and goes up as one more commit; never by force.
//   merge    as in a project: only what was looked at, only when the host's rules allow it. The folder then goes back to its main branch.
//
// Repairing and merging by themselves are two switches of each single pull request, both off at first.
use crate::chain::git;
use crate::chats::PLAIN;
use crate::core::Shared;
use crate::projects::one_line;
use crate::pullfix::{ROUNDS, can_merge, given_up, mending, to_do, trouble, unsolved};
use crate::pulls::{Remote, branch_name, is_open, kind_name, new_page, no_answer, runs_on_host};
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// a repair that never came to an end is given up after this time
const STALE: u64 = 6 * 3_600_000;

fn busy_key(sid: &str) -> String {
    format!("chat:{}", sid)
}

impl Shared {
    fn cp(&self, d: &Path, a: &[&str]) -> Result<String, String> {
        // (a repository's own hooks could have been written by a model)
        let hooks = format!("core.hooksPath={}", self.cfg.state_dir.join("no-hooks").to_string_lossy());
        git(&self.cfg, &[&["-c", &hooks][..], a].concat(), d).map(|o| String::from_utf8_lossy(&o).trim().to_string())
    }
    fn cp_changed(&self, d: &Path) -> Result<Vec<String>, String> {
        Ok(git(&self.cfg, &["status", "--porcelain", "-z", "--untracked-files=all", "--no-renames"], d).map(|o| crate::projects::porcelain(&o))?.into_iter().map(|x| x.1).collect())
    }
    /// in the middle of a merge?
    fn cp_merging(&self, d: &Path) -> Option<String> {
        self.cp(d, &["rev-parse", "--verify", "-q", "MERGE_HEAD"]).ok().filter(|s| !s.is_empty())
    }
    /// the chat, its folder and its pull request, where one may be worked on
    fn cp_of(&self, sid: &str) -> Result<(PathBuf, Value), String> {
        let (_, d) = self.place_of(sid)?;
        let p = self.lock().index["chats"][sid]["pull"].clone();
        if !p.is_object() || !is_open(&p) {
            return Err("This chat has no open pull request.".into());
        }
        Ok((d, p))
    }
    fn cp_put(&self, sid: &str, f: impl FnOnce(&mut Value)) {
        self.chat_put(sid, |r| {
            if r["pull"].is_object() {
                f(&mut r["pull"]);
            }
        });
        self.emit(json!({"t": "place", "sid": sid}));
    }
    fn cp_host(&self, d: &Path, p: &Value) -> Result<Remote, String> {
        if self.forced_local(d) {
            return Err("This folder stays on this PC.".into());
        }
        let r = Remote { host: str_of(p, "host").into(), slug: str_of(p, "slug").into(), kind: if p["kind"] == json!("github") { "github" } else { "other" } };
        if self.pull_remote(d).is_none_or(|o| o.host != r.host || o.slug != r.slug) {
            return Err(format!("This folder's origin is not {} any more.", r.slug));
        }
        Ok(r)
    }
    fn cp_gh(&self, r: &Remote, p: &Value) -> Result<(), String> {
        if p["number"].is_null() || !self.gh_ready(r) { Err("This needs GitHub's command line (gh), installed and signed in by you.".into()) } else { Ok(()) }
    }
    fn cp_say(&self, sid: &str, text: &str) {
        self.emit(json!({"t": "chat_note", "sid": sid, "text": text}));
    }

    /// what the panel shows of it: {"can", "why", "to", "p", "lines", "merge", "repair", "undo"}
    pub(crate) fn chat_pull_view(&self, sid: &str, d: &Path, g: &Value) -> Value {
        if g["isRepo"] != json!(true) || self.forced_local(d) {
            return Value::Null;
        }
        let Some(r) = self.pull_remote(d) else { return Value::Null };
        let p = self.lock().index["chats"][sid]["pull"].clone();
        let copy = self.lock().index["chats"][sid]["copy"].is_object();
        let level = if p["auto"]["merge"] == json!(true) { "all" } else if p["auto"]["fix"] == json!(true) { "fix" } else { "press" };
        let changed = g["changed"].as_u64().unwrap_or(0) > 0;
        let why = if copy {
            Some("This chat works in a copy. Bring its changes over first, then open the pull request.")
        } else if changed {
            Some("Commit your changes first.")
        } else {
            None
        };
        json!({
            "host": kind_name(r.kind), "why": why, "p": p,
            "lines": crate::pullfix::lines_of(&p, level),
            "merge": p.is_object() && can_merge(&p, false, true, now_ms()).is_ok(),
            "repair": p.is_object() && !trouble(&p).is_empty() && !mending(&p),
            "undo": p.is_object() && !mending(&p) && p["fix"]["left"] == json!(true),
        })
    }

    // ---------------------------------------------------------------- open
    /// what is committed here goes up as a pull request. Ok({"ask"}): something in it wants the owner's look first, nothing was sent
    pub fn chat_pull_open(self: &Arc<Self>, sid: &str, anyway: bool) -> Result<Value, String> {
        let (row, d) = self.place_of(sid)?;
        self.place_idle(sid)?;
        let _b = crate::pulls::busy(&busy_key(sid))?;
        if self.forced_local(&d) {
            return Err("This folder stays on this PC.".into());
        }
        if self.lock().index["chats"][sid]["copy"].is_object() {
            return Err("This chat works in a copy. Bring its changes over first, then open the pull request.".into());
        }
        if is_open(&self.lock().index["chats"][sid]["pull"]) {
            return Err("This chat has an open pull request already. Push adds your new commits to it.".into());
        }
        if !self.git_top(&d) {
            return Err("This folder is not a git repository.".into());
        }
        let r = self.pull_remote(&d).ok_or("This folder has no origin on a repository host yet.")?;
        if !self.cp_changed(&d)?.is_empty() {
            return Err("Commit your changes first.".into());
        }
        let base = self.pull_base(&d)?;
        self.git_net(&d, &["fetch", "-q", "--no-tags", "origin", &format!("+refs/heads/{}:refs/remotes/origin/{}", base, base)]).map_err(no_answer)?;
        let there = format!("refs/remotes/origin/{}", base);
        let log = self.cp(&d, &["log", "--format=%s", "-n", "60", &format!("{}..HEAD", there)])?;
        let subjects: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
        if subjects.is_empty() {
            return Err(format!("There is nothing new here: {} on {} has every commit already.", base, kind_name(r.kind)));
        }
        let title = one_line(if subjects.len() == 1 { subjects[0] } else { row["title"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or(subjects[0]) }, 72);
        let body = format!("{}\n\nOpened from a chat in Vabrik.", subjects.iter().take(20).map(|s| format!("- {}", one_line(s, 120))).collect::<Vec<_>>().join("\n"));
        let on = self.cp(&d, &["symbolic-ref", "--short", "HEAD"]).map_err(|_| "This folder is not on a branch.".to_string())?;
        // (commits on the main branch itself: they go up on a branch of their own)
        let made = on == base;
        let branch = if made { format!("{}-{}", branch_name("chat", &title), rand_hex(2)) } else { on.clone() };
        if made {
            self.cp(&d, &["switch", "-q", "--no-track", "-c", &branch])?;
        }
        let back = |me: &Self| {
            if made {
                let _ = me.cp(&d, &["switch", "-q", &on]);
                let _ = me.cp(&d, &["branch", "-D", &branch]);
            }
        };
        match self.push_from(&format!("chat:{}", crate::place::key(&d)), PLAIN, &d, anyway) {
            Ok(v) if v["ask"].is_string() => {
                back(self);
                return Ok(v);
            }
            Ok(_) => {}
            Err(e) => {
                back(self);
                return Err(e);
            }
        }
        let head = self.cp(&d, &["rev-parse", "HEAD"])?;
        let mut p = json!({"commits": [head], "head": head, "title": title, "body": body, "branch": branch, "base": base, "from": if made { json!(on) } else { Value::Null }, "host": r.host, "slug": r.slug, "kind": r.kind,
            "at": now_ms(), "updated": now_ms(), "by": "owner", "state": "pushed", "number": null, "url": null, "note": null, "tested": null, "auto": {"fix": false, "merge": false}});
        if anyway {
            p["forced"] = json!(true);
        }
        if self.gh_ready(&r) {
            match self.pull_create(&r, &title, &body, &base, &branch, false) {
                Ok((url, n, draft)) => (p["state"], p["url"], p["number"], p["draft"]) = (json!("open"), json!(url), json!(n), json!(draft)),
                // (one that is there already for this branch is that one)
                Err(e) if e.contains("already exists") => self.pull_look(&r, &mut p)?,
                Err(e) => p["note"] = json!(format!("The branch is pushed, but gh did not open the pull request: {}", e)),
            }
        }
        if p["url"].is_null() {
            p["page"] = json!(new_page(&r, &base, &branch, &title, &body));
        }
        self.chat_put(sid, |c| c["pull"] = p.clone());
        self.emit(json!({"t": "place", "sid": sid}));
        Ok(json!({"ok": true, "pull": p}))
    }
    /// the owner's two switches of this one: "fix" (repair it by itself), "merge" (merge it by itself)
    pub fn chat_pull_set(self: &Arc<Self>, sid: &str, what: &str, on: bool) -> Result<Value, String> {
        if !matches!(what, "fix" | "merge") {
            return Err("There is no such switch.".into());
        }
        self.cp_of(sid)?;
        self.cp_put(sid, |p| {
            p["auto"][what] = json!(on);
            // (what stopped it before is looked at anew)
            (p["mergeTried"], p["mergeWhy"]) = (Value::Null, Value::Null);
        });
        if on {
            let (me, sid) = (self.clone(), sid.to_string());
            std::thread::spawn(move || _ = me.chat_pull_look(&sid));
        }
        Ok(json!({"ok": true}))
    }

    pub fn chat_pull_page(&self, sid: &str) -> Result<Value, String> {
        let (_, p) = self.cp_of(sid)?;
        let u = p["url"].as_str().or(p["page"].as_str()).unwrap_or("").to_string();
        if !u.starts_with(&format!("https://{}/", str_of(&p, "host"))) {
            return Err(format!("Vabrik does not know {}'s page for this. The branch is {}.", str_of(&p, "host"), str_of(&p, "branch")));
        }
        if !self.cfg.test_mode {
            crate::projects::shell_open("open", &u)?;
        }
        self.cp_put(sid, |p| p["visited"] = json!(true));
        Ok(json!({"ok": true, "url": u}))
    }
    /// the owner pushed from here: their commit is on it now
    pub(crate) fn chat_pull_pushed(&self, sid: &str, d: &Path, anyway: bool) {
        let Ok((_, p)) = self.cp_of(sid) else { return };
        let Ok(head) = self.cp(d, &["rev-parse", "HEAD"]) else { return };
        if self.cp(d, &["symbolic-ref", "--short", "HEAD"]).as_deref() == Ok(str_of(&p, "branch")) && p["head"] != json!(head) {
            self.cp_put(sid, |p| {
                p["commits"].as_array_mut().map(|a| a.push(json!(head)));
                (p["head"], p["updated"], p["checks"], p["mergeable"], p["tested"], p["fixNote"]) = (json!(head), json!(now_ms()), Value::Null, Value::Null, Value::Null, Value::Null);
                if anyway {
                    p["forced"] = json!(true);
                }
            });
        }
    }

    // ---------------------------------------------------------------- look, and go on
    pub fn chat_pull_look(self: &Arc<Self>, sid: &str) -> Result<Value, String> {
        let (d, was) = self.cp_of(sid)?;
        let r = self.cp_host(&d, &was)?;
        let mut q = was.clone();
        if self.gh_ready(&r) { self.pull_look(&r, &mut q)? } else { self.pull_guess(&d, &mut q)? }
        q["looked"] = json!(now_ms());
        self.cp_put(sid, |p| {
            for k in ["state", "number", "url", "draft", "checks", "review", "comments", "mergeable", "looked", "closedAt", "head", "asked", "spoke"] {
                p[k] = q[k].clone();
            }
        });
        let n = q["number"].as_u64().unwrap_or(0);
        if !is_open(&q) {
            if q["state"] == json!("merged") {
                let here = self.cp_home(sid, &d, &q);
                self.cp_say(sid, &format!("Pull request #{} is merged{}", n, if here { ", and your folder has it" } else { "" }));
            }
        } else if q["checks"]["fail"].as_u64().unwrap_or(0) > was["checks"]["fail"].as_u64().unwrap_or(0) {
            self.cp_say(sid, &format!("A check failed on pull request #{}", n));
        }
        self.cp_go_on(sid, now_ms());
        Ok(json!({"ok": true}))
    }
    /// what the owner's switches let happen by itself, after a look
    fn cp_go_on(self: &Arc<Self>, sid: &str, now: u64) {
        let Ok((d, p)) = self.cp_of(sid) else { return };
        if str_of(&p, "state") != "open" {
            return;
        }
        if mending(&p) {
            if now.saturating_sub(p["fix"]["at"].as_u64().unwrap_or(now)) > STALE {
                self.cp_fault(sid, "The repair was not finished.");
            }
            return;
        }
        if trouble(&p).is_empty() && p["checks"]["running"].as_u64().unwrap_or(0) == 0 && p["checks"]["pass"].as_u64().unwrap_or(0) > 0 && p["fix"]["n"].as_u64().unwrap_or(0) > 0 {
            self.cp_put(sid, |p| p["fix"]["n"] = json!(0));
        }
        if p["auto"]["fix"] == json!(true) && to_do(&p) {
            if given_up(&p) {
                if p["fixNote"].is_null() {
                    self.cp_put(sid, |p| p["fixNote"] = json!(format!("{} repairs did not help. Look at it yourself.", ROUNDS)));
                }
            } else if let Err(e) = self.chat_pull_fix(sid, true) {
                self.cp_put(sid, |p| p["fixNote"] = json!(format!("Not repaired by itself: {}", e)));
            }
            return;
        }
        if p["auto"]["merge"] == json!(true) && (p["mergeTried"] != p["head"] || now.saturating_sub(p["mergeAt"].as_u64().unwrap_or(now)) > crate::pullfix::AGAIN) {
            // (the folder's own tests count as much as a check there: run once for each commit)
            if let Some(cmd) = self.chat_tests(&d).filter(|_| p["tested"] != p["head"] && p["tests"] != p["head"] && self.cp(&d, &["rev-parse", "HEAD"]).is_ok_and(|h| p["head"] == json!(h)) && self.cp_changed(&d).is_ok_and(|l| l.is_empty())) {
                let good = crate::testrun::exec(&self.cfg, &cmd, &d, crate::place::TEST_MS)["pass"] == json!(true);
                self.cp_put(sid, |p| {
                    p["tests"] = p["head"].clone();
                    p["tested"] = if good { p["head"].clone() } else { Value::Null };
                });
            }
            let Ok((_, p)) = self.cp_of(sid) else { return };
            let r = can_merge(&p, true, self.chat_tests(&d).is_some(), now).and_then(|_| self.chat_pull_merge(sid, true, now).map(|_| ()));
            if let Err(e) = r {
                self.cp_put(sid, |p| p["mergeWhy"] = json!(e));
            }
        }
    }
    /// every open one now and then (pulls.rs pulls_tick)
    pub(crate) fn chat_pulls_tick(self: &Arc<Self>) {
        let l: Vec<String> = self.lock().index["chats"].as_object().into_iter().flatten().filter(|(_, r)| r["pull"]["kind"] == json!("github") && is_open(&r["pull"])).map(|(k, _)| k.clone()).collect();
        for s in l {
            let _ = self.chat_pull_look(&s);
        }
    }

    // ---------------------------------------------------------------- repair
    fn cp_fault(&self, sid: &str, why: &str) {
        self.cp_put(sid, |p| {
            p["fix"]["open"] = json!(false);
            p["fixNote"] = json!(why);
        });
    }
    /// the chat is told what is wrong with it. Its answer's changes go up when they pass (cp_done)
    pub fn chat_pull_fix(self: &Arc<Self>, sid: &str, itself: bool) -> Result<Value, String> {
        let (d, p) = self.cp_of(sid)?;
        self.place_idle(sid)?;
        let b = crate::pulls::busy(&busy_key(sid))?;
        let r = self.cp_host(&d, &p)?;
        self.cp_gh(&r, &p)?;
        if mending(&p) {
            return Err("A repair of it is on its way.".into());
        }
        let l = trouble(&p);
        if l.is_empty() {
            return Err("There is nothing to repair: no check failed, nobody asked for changes, and it fits.".into());
        }
        if self.question_open(sid).is_some() {
            return Err("The chat waits for an answer from you.".into());
        }
        let (branch, base, n) = (str_of(&p, "branch"), str_of(&p, "base"), p["number"].as_u64().unwrap_or(0));
        if self.cp(&d, &["symbolic-ref", "--short", "HEAD"]).as_deref() != Ok(branch) {
            return Err(format!("Your folder is on another branch now. Switch to {} first.", branch));
        }
        // (what an earlier repair left goes on; anything else that is not committed is the owner's)
        let left = p["fix"]["left"] == json!(true);
        if !left && !self.cp_changed(&d)?.is_empty() {
            return Err("The folder has changes that are not committed. Commit or undo them first.".into());
        }
        for x in [branch, base] {
            self.git_net(&d, &["fetch", "-q", "--no-tags", "origin", &format!("+refs/heads/{}:refs/remotes/origin/{}", x, x)]).map_err(no_answer)?;
        }
        if !left {
            self.cp(&d, &["merge", "-q", "--ff-only", &format!("refs/remotes/origin/{}", branch)]).map_err(|_| "This branch and the one on the host both have new commits. Bring them together first.".to_string())?;
        }
        let mut both = self.cp_merging(&d).is_some();
        if l.contains(&"conflict") && !both {
            // (the marks stay in the files, and what is committed next has both sides behind it)
            both = true;
            let e = self.cp(&d, &["merge", "-q", "--no-ff", "--no-commit", &format!("refs/remotes/origin/{}", base)]).err();
            if let (Some(e), None) = (e, self.cp_merging(&d)) {
                return Err(format!("{} could not be merged into it: {}", base, one_line(&e, 200)));
            }
        }
        let marks = self.cp_marks(&d);
        let tip = self.cp(&d, &["rev-parse", "HEAD"])?;
        let begin = |asked: &str| {
            self.cp_put(sid, |p| {
                let n = p["fix"]["n"].as_u64().unwrap_or(0) + 1;
                p["fix"] = json!({"n": n, "head": tip, "asked": asked, "at": now_ms(), "open": true, "itself": itself, "left": false, "why": l});
                p["fixNote"] = Value::Null;
            })
        };
        if both && marks.is_empty() && l == ["conflict"] {
            begin(str_of(&p["fix"], "asked"));
            drop(b);
            self.cp_done(sid);
            return Ok(json!({"ok": true, "own": true}));
        }
        let (words, asked) = self.fix_words(&r, &p, &l)?;
        let what: Vec<&str> = [("checks", "a check failed"), ("review", "changes were asked for"), ("conflict", "it does not fit any more")].iter().filter(|x| l.contains(&x.0)).map(|x| x.1).collect();
        let mut t = format!("Pull request #{} (\"{}\") needs a repair: {}.\n", n, str_of(&p, "title"), what.join(", "));
        if !marks.is_empty() {
            t.push_str(&format!("\n{} has changed the same lines since. The folder already holds both; what is left are the marked places (<<<<<<< to >>>>>>>) in: {}. Keep what both sides wanted.\n", base, marks.join(", ")));
        }
        t.push_str(&words);
        let first = format!(
            "{} Repair it here in the folder, in the files. Do not commit or push: when your answer is finished, Vabrik runs the tests, commits what you changed and adds it to the pull request.",
            if itself { "The owner has set this one to be repaired by itself; nobody may be at the PC now." } else { "The owner pressed Repair." }
        );
        begin(&asked);
        if let Err(e) = self.chat_send(sid, &crate::pullfix::front(n, &first, &t), &[]) {
            self.cp_fault(sid, &format!("The repair did not begin: {}", e));
            return Err(e);
        }
        Ok(json!({"ok": true}))
    }
    /// files with places where nobody chose between two sides
    fn cp_marks(&self, d: &Path) -> Vec<String> {
        let o = git(&self.cfg, &["diff", "--name-only", "-z", "--diff-filter=U"], d).unwrap_or_default();
        o.split(|b| *b == 0).filter(|x| !x.is_empty()).map(|x| String::from_utf8_lossy(x).into_owned()).filter(|f| std::fs::read(d.join(os_path(f))).map_or(true, |b| unsolved(&String::from_utf8_lossy(&b)))).collect()
    }
    /// a chat's turn is over (core.rs turn_ended): was it a repair?
    pub(crate) fn chat_pull_turned(self: &Arc<Self>, sid: &str, well: bool) {
        if !mending(&self.lock().index["chats"][sid]["pull"]) {
            return;
        }
        let (me, sid) = (self.clone(), sid.to_string());
        std::thread::spawn(move || {
            // (a formatter of the owner's may still be at the files)
            me.hooks_wait(&sid);
            if well {
                me.cp_done(&sid)
            } else {
                me.cp_put(&sid, |p| p["fix"]["left"] = json!(true));
                me.cp_fault(&sid, "The model did not finish the repair. What it changed is still in the folder.");
            }
        });
    }
    /// the repair is made: tested, looked through, committed, pushed. What does not pass stays in the folder, and the owner reads why
    pub(crate) fn cp_done(self: &Arc<Self>, sid: &str) {
        let Ok(_b) = crate::pulls::busy(&busy_key(sid)) else { return };
        let Ok((d, p)) = self.cp_of(sid) else { return };
        if !mending(&p) || crate::queue::at_work(&self.lock(), sid) {
            return;
        }
        let r = self.cp_up(sid, &d, &p);
        self.cp_put(sid, |x| {
            x["fix"]["open"] = json!(false);
            match &r {
                Ok((head, tested)) => {
                    x["commits"].as_array_mut().map(|a| a.push(json!(head)));
                    (x["head"], x["updated"], x["checks"], x["mergeable"]) = (json!(head), json!(now_ms()), Value::Null, Value::Null);
                    x["tested"] = if *tested { json!(head) } else { Value::Null };
                    (x["fixNote"], x["fix"]["left"]) = (Value::Null, json!(false));
                }
                Err((e, left)) => (x["fixNote"], x["fix"]["left"]) = (json!(e), json!(left)),
            }
        });
        self.emit(json!({"t": "git_changed", "pid": PLAIN}));
        let n = p["number"].as_u64().unwrap_or(0);
        match r {
            Ok(_) => self.cp_say(sid, &format!("The repair is on pull request #{}", n)),
            Err((e, _)) => self.cp_say(sid, &format!("The repair of pull request #{} did not go out: {}", n, one_line(&e, 160))),
        }
    }
    /// Err: why not, and whether something of it lies uncommitted in the folder
    fn cp_up(self: &Arc<Self>, sid: &str, d: &Path, p: &Value) -> Result<(String, bool), (String, bool)> {
        let all = |e: String| (e, true);
        let r = self.cp_host(d, p).map_err(all)?;
        if self.cp(d, &["symbolic-ref", "--short", "HEAD"]).as_deref() != Ok(str_of(p, "branch")) {
            return Err(("The folder is on another branch now.".into(), true));
        }
        let tip = str_of(&p["fix"], "head").to_string();
        let onto = self.cp_merging(d);
        let changed = self.cp_changed(d).map_err(all)?;
        let moved = self.cp(d, &["rev-parse", "HEAD"]).map_err(all)? != tip;
        if changed.is_empty() && onto.is_none() && !moved {
            return Err(("The model changed nothing. Read its answer.".into(), false));
        }
        if let Some(f) = self.cp_marks(d).first() {
            return Err((format!("{} still has a place where nobody chose between the two sides.", f), true));
        }
        let mut tested = false;
        if let Some(cmd) = self.chat_tests(d) {
            let t = crate::testrun::exec(&self.cfg, &cmd, d, crate::place::TEST_MS);
            if t["pass"] != json!(true) {
                return Err((format!("The tests fail (exit {}): {}", t["exit"], one_line(&crate::pulls::tail_of(str_of(&t, "output"), 300), 300)), true));
            }
            tested = true;
        }
        // (what the other branch brings in was looked at there: only what differs from both sides is new)
        let names = |from: &str| -> Result<Vec<String>, String> { Ok(self.cp(d, &["-c", "core.quotepath=off", "diff", "--name-only", from])?.lines().map(String::from).collect()) };
        if !changed.is_empty() || onto.is_some() {
            self.hooks_commit(d, &format!("Repair: {}", str_of(p, "title"))).map_err(|e| (one_line(&e, 400), true))?;
            self.cp(d, &["add", "-A", "--", ".", ":(exclude).agents/hooks.json"]).map_err(all)?;
        }
        let mut new = names(&tip).map_err(all)?;
        if let Some(o) = &onto {
            let other = names(o).map_err(all)?;
            new.retain(|f| other.contains(f));
        }
        if let Some(f) = new.iter().find(|f| runs_on_host(f)) {
            return Err((format!("It changes what {} runs by itself ({}). Look at it, then commit and push it yourself.", kind_name(r.kind), f), true));
        }
        if !changed.is_empty() || onto.is_some() {
            let why: Vec<&str> = p["fix"]["why"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let m = if why == ["conflict"] { format!("Merge {} into {}", str_of(p, "base"), str_of(p, "branch")) } else { format!("Repair: {}", one_line(str_of(p, "title"), 60)) };
            self.cp(d, &["commit", "-q", "--no-verify", "-m", &m]).map_err(|e| (format!("git commit failed: {}", e), true))?;
        }
        let head = self.cp(d, &["rev-parse", "HEAD"]).map_err(all)?;
        match self.push_from(&format!("chat:{}", crate::place::key(d)), PLAIN, d, false) {
            Ok(v) if v["ask"].is_string() => Err(("It is committed here and waits for your Push.".into(), false)),
            Ok(_) => {
                let _ = sid;
                Ok((head, tested))
            }
            Err(e) => Err((format!("It is committed here, but {} did not take it: {}", kind_name(r.kind), one_line(&e, 200)), false)),
        }
    }
    /// what an unfinished repair left in the folder goes: back to the last commit. Asked for by the owner only
    pub fn chat_pull_undo(self: &Arc<Self>, sid: &str, sure: bool) -> Result<Value, String> {
        let (d, p) = self.cp_of(sid)?;
        self.place_idle(sid)?;
        if p["fix"]["left"] != json!(true) || mending(&p) {
            return Err("There is nothing of a repair left in the folder.".into());
        }
        let l = self.cp_changed(&d)?;
        if !sure {
            return Ok(json!({"ask": format!("This takes back everything that is not committed in the folder ({}), your own changes too. Git keeps them as a stash. Go on?", if l.len() == 1 { "1 file".into() } else { format!("{} files", l.len()) })}));
        }
        // (kept in git's own store for a while, in case it was wanted after all)
        if self.cp_merging(&d).is_some() {
            self.cp(&d, &["merge", "--abort"])?;
        }
        if !self.cp_changed(&d)?.is_empty() {
            self.cp(&d, &["stash", "push", "-q", "--include-untracked", "-m", "Vabrik: a repair that was taken back"])?;
        }
        self.cp_put(sid, |p| (p["fix"]["left"], p["fixNote"]) = (json!(false), Value::Null));
        Ok(json!({"ok": true}))
    }

    // ---------------------------------------------------------------- merge
    pub fn chat_pull_merge(self: &Arc<Self>, sid: &str, itself: bool, now: u64) -> Result<Value, String> {
        let _b = crate::pulls::busy(&busy_key(sid))?;
        let (d, was) = self.cp_of(sid)?;
        let r = self.cp_host(&d, &was)?;
        self.cp_gh(&r, &was)?;
        if itself && was["auto"]["merge"] != json!(true) {
            return Err("Merging by itself is off for this one.".into());
        }
        let mut p = was.clone();
        let done = self.merge_there(&r, &was, &mut p, itself, self.chat_tests(&d).is_some(), now);
        self.cp_put(sid, |x| *x = p.clone());
        let done = done?;
        let n = p["number"].as_u64().unwrap_or(0);
        let here = done && self.cp_home(sid, &d, &p);
        let t = match (done, p["note"].as_str()) {
            (true, _) => format!("Pull request #{} is merged{}{}", n, if itself { " by itself" } else { "" }, if here { ", and your folder has it" } else { "" }),
            (false, Some(x)) => format!("#{}: {}", n, x),
            (false, None) => format!("#{} is no draft any more", n),
        };
        self.cp_say(sid, &t);
        Ok(json!({"ok": true, "merged": done, "pulled": here, "say": t}))
    }
    /// after merging: the folder goes back to its main branch and has the newest of it, where nothing is lost by that
    fn cp_home(&self, sid: &str, d: &Path, p: &Value) -> bool {
        let base = str_of(p, "base");
        let there = format!("refs/remotes/origin/{}", base);
        let on = self.cp(d, &["symbolic-ref", "--short", "HEAD"]).unwrap_or_default();
        let clean = self.cp_changed(d).is_ok_and(|l| l.is_empty());
        if !clean || self.git_net(d, &["fetch", "-q", "--no-tags", "origin", &format!("+refs/heads/{}:{}", base, there)]).is_err() {
            return false;
        }
        let within = |a: &str, b: &str| self.cp(d, &["merge-base", "--is-ancestor", a, b]).is_ok();
        let mine = format!("refs/heads/{}", base);
        let ok = if on == base {
            self.cp(d, &["merge", "-q", "--ff-only", &there]).is_ok()
        } else if on == str_of(p, "branch") && within("HEAD", str_of(p, "head")) {
            // (its own main branch only moves when every commit of it is on the host by now, as itself or inside what was merged)
            match self.cp(d, &["rev-parse", "--verify", "-q", &mine]).is_err() || within(&mine, &there) || within(&mine, str_of(p, "head")) {
                true => self.cp(d, &["switch", "-q", "-C", base, &there]).is_ok(),
                false => false,
            }
        } else {
            false
        };
        if ok {
            self.cp_put(sid, |p| p["pulled"] = json!(true));
            self.emit(json!({"t": "git_changed", "pid": PLAIN}));
        }
        ok
    }
}
fn os_path(rel: &str) -> PathBuf {
    PathBuf::from(crate::os::native(rel))
}
