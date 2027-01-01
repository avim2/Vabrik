// The folder a chat without a project works in, and what the owner can do there beside talking (28 Dec: "seems like another
// chat gap ... make sure other chat gaps are plugged too"): git, a test command, the files, a copy of its own, another folder,
// a project made of it, and what was allowed there for good. The window shows it beside the chat (src/ui/placeui.rs), phone
// and terminal as a page (placeset below). Everything here is a press of the owner; no model has a tool for it.
//
//   chat_move    another folder from the next message on. The model's program starts anew there and is told what was said.
//                A chat that has seen a folder that stays on this PC never leaves for one that does not.
//   chat_copy    a git worktree of its own under state\worktrees\chats, on a branch vabrik/..., with what was not committed yet.
//                Nothing reaches the folder before "Bring it over", which overwrites no newer edit (chain.rs, the same check).
//   chat_project a project with this chat as its architect's.
use crate::chain::git;
use crate::chats::PLAIN;
use crate::core::Shared;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) const TEST_MS: u64 = 600_000;
const LISTED: usize = 400;
/// a file is shown up to this size
const SHOWN: u64 = 400_000;

/// test runs of chats' folders, the last of each: {"running", "at", "cmd", "pass", "output"}
static RUNS: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);
fn runs<T>(f: impl FnOnce(&mut HashMap<String, Value>) -> T) -> T {
    f(RUNS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}
pub(crate) fn key(d: &Path) -> String {
    let s = d.to_string_lossy();
    if cfg!(windows) { s.to_lowercase() } else { s.into_owned() }
}

/// the command that most likely tests what is in this folder
pub(crate) fn test_guess(d: &Path) -> Option<&'static str> {
    let has = |n: &str| d.join(n).is_file();
    let text = |n: &str| std::fs::read_to_string(d.join(n)).unwrap_or_default();
    if has("Cargo.toml") {
        return Some("cargo test");
    }
    if has("package.json") {
        let v: Value = serde_json::from_str(&text("package.json")).unwrap_or_default();
        return v["scripts"]["test"].as_str().filter(|t| !t.trim().is_empty() && !t.contains("no test specified")).map(|_| "npm test");
    }
    if has("go.mod") {
        return Some("go test ./...");
    }
    if has("gradlew") {
        return Some(if cfg!(windows) { "gradlew.bat test" } else { "./gradlew test" });
    }
    let names: Vec<String> = std::fs::read_dir(d).ok()?.flatten().take(2000).map(|e| e.file_name().to_string_lossy().to_lowercase()).collect();
    if names.iter().any(|n| n.ends_with(".sln") || n.ends_with(".csproj")) {
        return Some("dotnet test");
    }
    let py = |n: &String| n.starts_with("test_") && n.ends_with(".py");
    let below = || std::fs::read_dir(d.join("tests")).is_ok_and(|l| l.flatten().take(500).any(|e| py(&e.file_name().to_string_lossy().to_lowercase())));
    if has("pytest.ini") || has("conftest.py") || names.iter().any(py) || below() {
        return Some(if cfg!(windows) { "python -m pytest -q" } else { "python3 -m pytest -q" });
    }
    text("Makefile").lines().any(|l| l.starts_with("test:")).then_some("make test")
}

/// the separate copy that a chat in this folder works in, if it is one: only `state\\worktrees\\chats\\<name>` itself. It lies among
/// Vabrik's own files, and there, and nowhere else among them, the chat may write as in a folder of the owner's (freedom.rs)
pub(crate) fn copy_top(cfg: &Config, cwd: &Path) -> Option<PathBuf> {
    let top = cfg.state_dir.join("worktrees").join("chats");
    let real = crate::rules::real_near(cwd);
    (!cfg.state_dir.as_os_str().is_empty() && real.parent().is_some_and(|p| same_path(p, &crate::rules::real_near(&top)))).then(|| cwd.to_path_buf())
}

/// a name below the folder, and nothing else: no way up, no other drive, no link that leads out
fn below(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let r = Path::new(rel);
    if r.components().any(|c| !matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)) {
        return Err("That is not in this chat's folder.".into());
    }
    let p = root.join(r);
    let base = realpath(root).map_err(|_| "The folder is not there any more.".to_string())?;
    if !p.exists() {
        return Err("It is not there any more.".into());
    }
    if !crate::chain::real_inside(&p, &base) {
        return Err("That leads out of this chat's folder.".into());
    }
    Ok(p)
}

const LOST: &str = "This folder is not there any more. Put it back, or choose another one for this chat.";
const LOST_COPY: &str = "The folder this copy came from is not there any more. Put it back, or keep the copy as a folder of its own.";

/// what is said where the folder is no repository itself
pub(crate) fn no_git(g: &Value) -> String {
    match g["inside"].as_str() {
        Some(t) => format!("This folder is part of the repository {}. Open a chat there to commit or push.", t),
        None => "This folder has no git yet. Ask the model to set it up.".into(),
    }
}
fn git_say(cfg: &Config, args: &[&str], at: &Path) -> Result<String, String> {
    git(cfg, args, at).map(|o| String::from_utf8_lossy(&o).trim().to_string())
}
/// files that stand in a copy and nowhere else, because .gitignore names them, so that no commit has them. What programs fill by
/// themselves is not looked at (points.rs, NOT)
fn only_there(cfg: &Config, folder: &Path, path: &Path) -> Vec<String> {
    const MANY: usize = 20_000;
    let not: Vec<&str> = crate::points::NOT.lines().filter_map(|l| l.strip_suffix('/')).collect();
    let made = |rel: &str| not.iter().any(|n| rel == *n || rel.ends_with(&format!("/{}", n)));
    let list = git(cfg, &["ls-files", "-z", "-o", "-i", "--directory", "--exclude-standard"], path).unwrap_or_default();
    let mut todo: Vec<String> = String::from_utf8_lossy(&list).split('\0').map(|n| n.trim_end_matches('/').to_string()).filter(|n| !n.is_empty()).collect();
    let (mut l, mut seen) = (std::collections::BTreeSet::new(), 0usize);
    while let Some(rel) = todo.pop() {
        seen += 1;
        if seen > MANY || made(&rel) || rel == ".agents/hooks.json" || rel.ends_with(".pyc") {
            continue;
        }
        let (here, there) = (path.join(crate::os::native(&rel)), folder.join(crate::os::native(&rel)));
        match std::fs::symlink_metadata(&here) {
            Ok(m) if m.is_dir() => todo.extend(std::fs::read_dir(&here).into_iter().flatten().flatten().map(|e| format!("{}/{}", rel, e.file_name().to_string_lossy()))),
            Ok(m) if m.is_file() => {
                let same = std::fs::metadata(&there).is_ok_and(|t| t.len() == m.len()) && std::fs::read(&there).ok() == std::fs::read(&here).ok();
                if !same {
                    l.insert(rel);
                }
            }
            _ => {}
        }
    }
    l.into_iter().collect()
}

impl Shared {
    /// the chat's row and folder, whether that is there or not
    fn place_row(&self, sid: &str) -> Result<(Value, PathBuf), String> {
        let row = self.chat_row(sid).filter(|r| r["research"] != json!(true)).ok_or("That chat is not there any more.")?;
        if row["project"].is_string() {
            return Err("This chat belongs to a project: its page has all this.".into());
        }
        let d = PathBuf::from(str_of(&row, "cwd"));
        Ok((row, d))
    }
    /// ... and there it is; a project's chat has the project's pages for all this
    pub(crate) fn place_of(&self, sid: &str) -> Result<(Value, PathBuf), String> {
        let (row, d) = self.place_row(sid)?;
        if !d.is_dir() {
            return Err(format!("The folder is not there any more: {}", d.display()));
        }
        Ok((row, d))
    }
    pub(crate) fn place_idle(&self, sid: &str) -> Result<(), String> {
        let mut c = self.lock();
        // (a message that did not go out waits for the owner, not for a model)
        let busy = c.live_by_sid(sid).is_some_and(|l| l.streaming || l.sending) || crate::chats::waits(&c.index, sid);
        if busy { Err("It is still at work. Stop it first.".into()) } else { Ok(()) }
    }
    pub(crate) fn chat_tests(&self, d: &Path) -> Option<String> {
        let c = self.lock();
        c.projects.recs.get(PLAIN)?["testsAt"][key(d)].as_str().map(String::from)
    }
    /// everything the panel shows
    pub fn chat_place(&self, sid: &str) -> Result<Value, String> {
        let (row, d) = self.place_row(sid)?;
        let copy = self.lock().index["chats"][sid]["copy"].clone();
        let home = if copy.is_object() { PathBuf::from(str_of(&copy, "folder")) } else { d.clone() };
        // moved, renamed, deleted, or on a drive that is not there: all that is left is another folder, or the copy as one of its own
        if !home.is_dir() {
            return Ok(json!({"sid": sid, "cwd": d.to_string_lossy(), "home": home.to_string_lossy(), "title": row["title"], "name": basename(&home.to_string_lossy()), "lost": if copy.is_object() { LOST_COPY } else { LOST }, "copy": copy}));
        }
        let shared = same_path(&d, &self.cfg.workspace.join("Chats"));
        let mut git = if shared || !d.is_dir() { json!({"isRepo": false}) } else { self.git_of(&d, &format!("chat:{}", key(&d)))? };
        if git["isRepo"] == json!(false) && !shared {
            // (a folder below the top of a repository: a second one inside it would be a mistake)
            git["inside"] = json!(git_say(&self.cfg, &["rev-parse", "--show-toplevel"], &d).ok().filter(|t| !t.is_empty()).map(|t| crate::os::native(&t)));
        }
        let cmd = self.chat_tests(&home);
        let pull = self.chat_pull_view(sid, &home, &git);
        let project = {
            let c = self.lock();
            c.projects.recs.iter().find(|(k, r)| *k != PLAIN && same_path(Path::new(str_of(r, "folder")), &home)).map(|(k, r)| json!({"id": k, "name": r["name"]}))
        };
        Ok(json!({
            "sid": sid, "cwd": d.to_string_lossy(), "home": home.to_string_lossy(), "title": row["title"],
            "name": if shared { "Folder for chats".into() } else { basename(&home.to_string_lossy()) },
            "shared": shared, "locked": self.forced_local(&home), "copy": copy, "pull": pull, "git": git, "project": project,
            "tests": {"cmd": cmd, "guess": if shared { None } else { test_guess(&d) }, "last": runs(|m| m.get(&key(&d)).cloned())},
            "rules": self.chat_rules(&d.to_string_lossy()),
        }))
    }

    // ---------------------------------------------------------------- git
    pub fn chat_commit(self: &Arc<Self>, sid: &str, msg: &str) -> Result<Value, String> {
        let (_, d) = self.place_of(sid)?;
        let r = self.git_commit(&d, msg)?;
        self.emit(json!({"t": "place", "sid": sid}));
        Ok(r)
    }
    pub fn chat_push(self: &Arc<Self>, sid: &str, anyway: bool) -> Result<Value, String> {
        let (_, d) = self.place_of(sid)?;
        if self.lock().index["chats"][sid]["copy"].is_object() {
            return Err("This chat works in a copy. Bring its work over first, then push from the folder.".into());
        }
        self.plain_record();
        let r = self.push_from(&format!("chat:{}", key(&d)), PLAIN, &d, anyway);
        if r.as_ref().is_ok_and(|v| v["ok"] == json!(true)) {
            self.chat_pull_pushed(sid, &d, anyway);
        }
        self.emit(json!({"t": "place", "sid": sid}));
        r
    }
    pub fn chat_pull(self: &Arc<Self>, sid: &str) -> Result<Value, String> {
        let (_, d) = self.place_of(sid)?;
        self.place_idle(sid)?;
        self.git_pull(&d)?;
        self.emit(json!({"t": "place", "sid": sid}));
        Ok(json!({"ok": true}))
    }

    // ---------------------------------------------------------------- tests
    /// the command that tests this folder is kept
    pub(crate) fn chat_test_cmd(self: &Arc<Self>, sid: &str, cmd: &str) -> Result<(), String> {
        let (_, d) = self.place_of(sid)?;
        let cmd = cmd.trim().to_string();
        if cmd.is_empty() {
            return Err("Write the command that runs the tests.".into());
        }
        let home = self.lock().index["chats"][sid]["copy"]["folder"].as_str().map(PathBuf::from).unwrap_or(d.clone());
        if self.chat_tests(&home).as_deref() != Some(&cmd) {
            self.plain_record();
            let (k, c2) = (key(&home), cmd.clone());
            self.with_proj(PLAIN, |r| {
                if !r["testsAt"].is_object() {
                    r["testsAt"] = json!({});
                }
                r["testsAt"][k] = json!(c2);
                Ok(())
            })?;
        }
        Ok(())
    }
    /// runs the test command, which is kept for this folder. Comes back when it is over
    pub fn chat_test(self: &Arc<Self>, sid: &str, cmd: &str) -> Result<Value, String> {
        self.chat_test_cmd(sid, cmd)?;
        let (_, d) = self.place_of(sid)?;
        let cmd = cmd.trim().to_string();
        let k = key(&d);
        if runs(|m| m.get(&k).is_some_and(|r| r["running"] == json!(true))) {
            return Err("The tests are running already.".into());
        }
        runs(|m| m.insert(k.clone(), json!({"running": true, "at": now_ms(), "cmd": cmd})));
        self.emit(json!({"t": "place", "sid": sid}));
        let mut r = crate::testrun::exec(&self.cfg, &cmd, &d, TEST_MS);
        r["at"] = json!(now_ms());
        r["cmd"] = json!(cmd);
        runs(|m| m.insert(k, r.clone()));
        self.emit(json!({"t": "place", "sid": sid}));
        Ok(r)
    }

    // ---------------------------------------------------------------- files
    pub fn chat_files(&self, sid: &str, rel: &str) -> Result<Value, String> {
        let (_, d) = self.place_of(sid)?;
        let at = below(&d, rel)?;
        let mut l: Vec<(bool, String, u64)> = std::fs::read_dir(&at)
            .map_err(|e| format!("It could not be read: {}", e))?
            .flatten()
            .map(|e| (e.file_type().is_ok_and(|t| t.is_dir()), e.file_name().to_string_lossy().into_owned(), e.metadata().map(|m| m.len()).unwrap_or(0)))
            .filter(|e| e.1 != ".git")
            .collect();
        l.sort_by_key(|e| (!e.0, e.1.to_lowercase()));
        let more = l.len().saturating_sub(LISTED);
        l.truncate(LISTED);
        let list: Vec<Value> = l.into_iter().map(|(dir, n, size)| json!({"name": n, "dir": dir, "size": size})).collect();
        Ok(json!({"rel": rel, "list": list, "more": more}))
    }
    /// a file to be read: its text, or why there is none to show
    pub fn chat_file(&self, sid: &str, rel: &str) -> Result<Value, String> {
        let (_, d) = self.place_of(sid)?;
        let p = below(&d, rel)?;
        let m = p.metadata().map_err(|e| e.to_string())?;
        if !m.is_file() {
            return Err("That is no file.".into());
        }
        let why = if m.len() > SHOWN { Some("It is too long to show here.") } else { None };
        let text = why.is_none().then(|| std::fs::read(&p).unwrap_or_default()).filter(|b| !b.contains(&0)).map(|b| String::from_utf8_lossy(&b).into_owned());
        let why = why.or(text.is_none().then_some("It is no text."));
        Ok(json!({"rel": rel, "size": m.len(), "text": text, "why": why, "runs": crate::projects::runnable(&p)}))
    }
    /// opens it in its own program, or (`show`) its folder in Explorer. What would run as a program is only shown
    pub fn chat_file_open(&self, sid: &str, rel: &str, show: bool) -> Result<Value, String> {
        let (_, d) = self.place_of(sid)?;
        let p = below(&d, rel)?;
        if show {
            crate::os::reveal(&p)?;
        } else if p.is_dir() {
            crate::projects::shell_open("open", &p.to_string_lossy())?;
        } else if crate::projects::runnable(&p) {
            return Err("It would run as a program. Show it in its folder and start it there.".into());
        } else {
            let (verb, file) = crate::projects::open_call(&p);
            crate::projects::shell_open(&verb, &file)?;
        }
        Ok(json!({"ok": true}))
    }

    // ---------------------------------------------------------------- another folder
    pub fn chat_move(self: &Arc<Self>, sid: &str, to: &str) -> Result<Value, String> {
        let (_, was) = self.place_row(sid)?;
        if to.trim().is_empty() {
            return Err("Name the folder.".into());
        }
        if self.lock().index["chats"][sid]["copy"].is_object() {
            return Err("This chat works in a copy. Bring its work over or drop it first.".into());
        }
        let d = resolve(&self.cfg.workspace, to.trim());
        if !d.is_dir() {
            return Err(format!("There is no such folder: {}", d.display()));
        }
        if same_path(&d, &was) {
            return Ok(json!({"ok": true, "cwd": was.to_string_lossy()}));
        }
        self.chat_put_in(sid, &was, &d, "")?;
        let mut c = self.lock();
        self.add_recent(&mut c, &d.to_string_lossy());
        drop(c);
        Ok(json!({"ok": true, "cwd": d.to_string_lossy()}))
    }
    /// the chat works in `d` from its next message on
    fn chat_put_in(self: &Arc<Self>, sid: &str, was: &Path, d: &Path, more: &str) -> Result<(), String> {
        self.place_idle(sid)?;
        // what it knows of a folder that stays here must not travel on to a place where any model may answer
        if self.forced_local(was) && !self.forced_local(d) {
            return Err("This chat has seen a folder that stays on this PC, so it cannot go on elsewhere. Begin a new chat there.".into());
        }
        let p = self.chat_pick(sid);
        if p.own {
            self.may_answer(None, d, &p.model)?;
        }
        self.chat_anew(sid, Some(d))?;
        self.point_settled(sid);
        crate::points::forget_folder(&self.cfg, sid);
        let note = format!("(Vabrik: from now on this chat works in another folder: {}. Until now it was {}.{})", d.display(), was.display(), more);
        self.chat_put(sid, |r| r["note"] = json!(note));
        self.push_sessions();
        self.emit(json!({"t": "moved", "sid": sid, "cwd": d.to_string_lossy()}));
        Ok(())
    }
    /// the program behind a chat ends, and the next message starts another that is told what was said (points.rs, told_anew)
    fn chat_anew(&self, sid: &str, cwd: Option<&Path>) -> Result<(), String> {
        let row = self.chat_row(sid).ok_or("That chat is not there any more.")?;
        let f = PathBuf::from(str_of(&row, "file"));
        let _rests = self.chat_rests(sid);
        let was = crate::chats::lines(&f);
        let mut l = crate::points::with_earlier(crate::points::told_anew(was.clone()), &was);
        let head = l.iter_mut().find(|o| o["type"] == json!("session")).ok_or("The chat could not be read.")?;
        if let Some(d) = cwd {
            head["cwd"] = json!(d.to_string_lossy());
        }
        let t: String = l.iter().map(|o| format!("{}\n", o)).collect();
        crate::points::whole(&f, t.as_bytes()).map_err(|e| format!("The chat could not be changed: {}", e))?;
        self.header_anew(&f);
        Ok(())
    }

    // ---------------------------------------------------------------- a copy of its own
    pub fn chat_copy(self: &Arc<Self>, sid: &str) -> Result<Value, String> {
        let (_, d) = self.place_of(sid)?;
        self.place_idle(sid)?;
        if self.lock().index["chats"][sid]["copy"].is_object() {
            return Err("This chat has a copy already.".into());
        }
        if self.forced_local(&d) {
            return Err("This folder stays as it is on this PC: nothing makes copies of it elsewhere.".into());
        }
        let say = |a: &[&str], at: &Path| git(&self.cfg, a, at).map(|o| String::from_utf8_lossy(&o).trim().to_string());
        if !self.git_top(&d) || say(&["rev-parse", "--verify", "HEAD"], &d).is_err() {
            return Err("A copy needs a folder with git and at least one commit. Ask the model to set git up here.".into());
        }
        let n = rand_hex(4);
        let path = self.cfg.state_dir.join("worktrees").join("chats").join(&n);
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let branch = format!("vabrik/{}", n);
        git(&self.cfg, &["worktree", "add", "-q", "-b", &branch, &path.to_string_lossy(), "HEAD"], &d).map_err(|e| format!("The copy could not be made: {}", e))?;
        let made = (|| {
            // what is not committed yet goes along: it is what the owner sees in the folder
            let changed = git(&self.cfg, &["status", "--porcelain", "-z", "--untracked-files=all", "--no-renames"], &d).map(|o| crate::projects::porcelain(&o))?;
            for (_, rel) in &changed {
                let (from, to) = (d.join(crate::os::native(rel)), path.join(crate::os::native(rel)));
                match std::fs::symlink_metadata(&from) {
                    Ok(m) if m.is_file() => {
                        std::fs::create_dir_all(to.parent().unwrap_or(&path)).map_err(|e| e.to_string())?;
                        std::fs::copy(&from, &to).map_err(|e| format!("{}: {}", rel, e))?;
                    }
                    Err(_) => _ = std::fs::remove_file(&to),
                    _ => {}
                }
            }
            self.copy_commit(&path, "What was not committed yet")?;
            say(&["rev-parse", "HEAD"], &path)
        })();
        let base = match made {
            Ok(b) => b,
            Err(e) => {
                self.copy_gone(&d, &path, Some(&branch));
                return Err(format!("The copy could not be made: {}", e));
            }
        };
        if let Err(e) = self.chat_put_in(sid, &d, &path, " It is a copy of that folder on a branch of its own; the owner brings the work over when they like it. Files that git ignores, such as installed packages, are not in it.") {
            self.copy_gone(&d, &path, Some(&branch));
            return Err(e);
        }
        self.rules_follow(&d, &path, true);
        self.chat_put(sid, |r| r["copy"] = json!({"folder": d.to_string_lossy(), "path": path.to_string_lossy(), "branch": branch, "base": base}));
        self.push_sessions();
        self.emit(json!({"t": "place", "sid": sid}));
        Ok(json!({"ok": true, "cwd": path.to_string_lossy()}))
    }
    /// everything in the copy, committed on its branch by Vabrik
    pub(crate) fn copy_commit(&self, path: &Path, msg: &str) -> Result<(), String> {
        git(&self.cfg, &["add", "-A", "--", ".", ":(exclude).agents/hooks.json"], path)?;
        if git(&self.cfg, &["diff", "--cached", "--name-only"], path)?.is_empty() {
            return Ok(());
        }
        let hp = format!("core.hooksPath={}", self.cfg.state_dir.join("no-hooks").to_string_lossy());
        git(&self.cfg, &["-c", "user.name=Vabrik", "-c", "user.email=vabrik@localhost", "-c", "commit.gpgsign=false", "-c", &hp, "commit", "-q", "--no-verify", "-m", msg], path).map(|_| ())
    }
    fn copy_gone(&self, folder: &Path, path: &Path, branch: Option<&str>) {
        if inside(path, &self.cfg.state_dir.join("worktrees").join("chats")) {
            let _ = git(&self.cfg, &["worktree", "remove", "--force", &path.to_string_lossy()], folder);
            if let Some(b) = branch {
                let _ = git(&self.cfg, &["branch", "-D", b], folder);
            }
        }
    }
    fn copy_of(&self, sid: &str) -> Result<(PathBuf, PathBuf, Value), String> {
        let v = self.lock().index["chats"][sid]["copy"].clone();
        if !v.is_object() {
            return Err("This chat has no copy of its own.".into());
        }
        let folder = PathBuf::from(str_of(&v, "folder"));
        // (its git leads there: without that folder it can be neither looked at, brought over nor ended)
        if !folder.is_dir() {
            return Err(format!("{} ({})", LOST_COPY, folder.display()));
        }
        Ok((folder, PathBuf::from(str_of(&v, "path")), v))
    }
    /// the folder a copy came from is gone: from now on the copy is a folder like any other
    pub fn chat_copy_keep(self: &Arc<Self>, sid: &str) -> Result<Value, String> {
        self.place_idle(sid)?;
        if self.copy_of(sid).is_ok() {
            return Err("The folder of this copy is there: bring its changes over, or end the copy.".into());
        }
        let v = self.lock().index["chats"][sid]["copy"].clone();
        let g = Path::new(str_of(&v, "path")).join(".git");
        if v.is_object() && g.is_file() {
            std::fs::remove_file(&g).map_err(|e| e.to_string())?;
        }
        self.chat_put(sid, |r| {
            r.as_object_mut().map(|o| o.remove("copy"));
        });
        self.push_sessions();
        self.emit(json!({"t": "place", "sid": sid}));
        Ok(json!({"ok": true}))
    }
    /// what the copy changed since it was made, or since it was last brought over
    pub fn chat_copy_diff(&self, sid: &str) -> Result<Value, String> {
        let (_, path, v) = self.copy_of(sid)?;
        self.copy_commit(&path, "Work of a chat")?;
        let o = git(&self.cfg, &["diff", "--no-color", "--no-ext-diff", "-U3", str_of(&v, "base"), "HEAD", "--"], &path)?;
        Ok(json!({"diff": String::from_utf8_lossy(&o).chars().take(1_500_000).collect::<String>()}))
    }
    /// its work into the folder. A file that has other text there by now stops all of it, and is named
    pub fn chat_copy_bring(self: &Arc<Self>, sid: &str) -> Result<Value, String> {
        self.place_idle(sid)?;
        let (folder, path, v) = self.copy_of(sid)?;
        self.copy_commit(&path, "Work of a chat")?;
        let mut r = json!({"cwd": folder.to_string_lossy(), "state": "done", "applied": null, "result": {"ok": true, "work": path.to_string_lossy(), "root": v["base"]}});
        let done = crate::chain::chain_apply_record(&self.cfg, &mut r).map_err(|e| {
            e.replace("The chain changed no files.", "There is nothing to bring over yet.").replace("Not applied", "Not brought over").replace("after this work began", "after the copy was made")
        })?;
        let head = git(&self.cfg, &["rev-parse", "HEAD"], &path).map(|o| String::from_utf8_lossy(&o).trim().to_string())?;
        self.chat_put(sid, |r| r["copy"]["base"] = json!(head));
        self.emit(json!({"t": "place", "sid": sid}));
        Ok(json!({"ok": true, "files": done["files"]}))
    }
    /// back into the folder; the copy goes, and with it what was not brought over
    pub fn chat_copy_end(self: &Arc<Self>, sid: &str, sure: bool) -> Result<Value, String> {
        let (folder, path, v) = self.copy_of(sid)?;
        self.place_idle(sid)?;
        let n = if path.is_dir() {
            self.copy_commit(&path, "Work of a chat")?;
            let o = git(&self.cfg, &["diff", "--name-only", str_of(&v, "base"), "HEAD", "--"], &path)?;
            String::from_utf8_lossy(&o).lines().count()
        } else {
            0
        };
        let only = only_there(&self.cfg, &folder, &path);
        if (n > 0 || !only.is_empty()) && !sure {
            let files = |n: usize| if n == 1 { "1 file".to_string() } else { format!("{} files", n) };
            let mut q = if n > 0 { format!("{} in the copy {} not been brought over. ", files(n), if n == 1 { "has" } else { "have" }) } else { String::new() };
            if let Some(f) = only.first() {
                q.push_str(&format!("{} that git ignores {} only in the copy: {}{}. ", files(only.len()), if only.len() == 1 { "is" } else { "are" }, f, if only.len() > 1 { " and others" } else { "" }));
            }
            return Ok(json!({"ask": format!("{}End it all the same?", q)}));
        }
        self.chat_put_in(sid, &path, &folder, " The copy is gone.")?;
        self.copy_gone(&folder, &path, Some(str_of(&v, "branch")));
        self.rules_follow(&path, &folder, false);
        self.chat_put(sid, |r| {
            r.as_object_mut().map(|o| o.remove("copy"));
        });
        self.push_sessions();
        self.emit(json!({"t": "place", "sid": sid}));
        Ok(json!({"ok": true, "cwd": folder.to_string_lossy()}))
    }
    /// the chat is being deleted: its copy goes, but work that was not brought over stays on the copy's branch, and the copy itself where it
    /// holds files that no branch has. Then: where it is
    pub(crate) fn copy_drop(&self, copy: &Value) -> Option<String> {
        if !copy.is_object() {
            return None;
        }
        let (folder, path) = (PathBuf::from(str_of(copy, "folder")), PathBuf::from(str_of(copy, "path")));
        let kept = self.copy_commit(&path, "Work of a deleted chat").is_ok();
        let same = git(&self.cfg, &["diff", "--quiet", str_of(copy, "base"), "HEAD", "--"], &path).is_ok();
        if kept && only_there(&self.cfg, &folder, &path).is_empty() {
            self.copy_gone(&folder, &path, same.then(|| str_of(copy, "branch")));
            return None;
        }
        path.is_dir().then(|| path.to_string_lossy().into_owned())
    }

    // ---------------------------------------------------------------- a project of it
    /// makes the chat's folder a project (or takes the one that is there) and the chat its architect's first
    pub fn chat_project(self: &Arc<Self>, sid: &str, name: &str) -> Result<Value, String> {
        let (_, d) = self.place_of(sid)?;
        self.place_idle(sid)?;
        if self.lock().index["chats"][sid]["copy"].is_object() {
            return Err("This chat works in a copy. Bring its work over or drop it first.".into());
        }
        if same_path(&d, &self.cfg.workspace.join("Chats")) {
            return Err("All chats without a folder share this one. Choose a folder for the project first.".into());
        }
        let had = {
            let c = self.lock();
            c.projects.recs.iter().find(|(k, r)| *k != PLAIN && same_path(Path::new(str_of(r, "folder")), &d)).map(|(k, _)| k.clone())
        };
        let p = self.chat_pick(sid);
        let pid = match had {
            Some(p) => p,
            None => {
                let m = if p.own { p.model.clone() } else { self.chat_first(&d)?.0 };
                let n = one_line(name, 80);
                // (a company's model has read this folder already, in this very chat: the project allows that company and no other)
                let (prov, _) = crate::projects::mref_of(&m);
                let b = crate::projects::CLOUD_PROVIDERS.contains(&prov.as_str()).then(|| json!({"mode": "cloud-ok", "providers": [prov]}));
                let v = self.project_create(if n.is_empty() { basename(&d.to_string_lossy()) } else { n }.as_str(), &d.to_string_lossy(), &m, b.as_ref())?;
                str_of(&v, "id").to_string()
            }
        };
        if p.own {
            self.may_answer(Some(&pid), &d, &p.model)?;
        }
        self.chat_anew(sid, None)?;
        self.with_proj(&pid, |r| {
            let l = r["sessions"].as_array_mut().ok_or("unknown project")?;
            if !l.contains(&json!(sid)) {
                l.push(json!(sid));
            }
            Ok(())
        })?;
        self.write_roster_file(&pid);
        self.chat_put(sid, |r| r["note"] = json!("(Vabrik: this chat is now the one of a project's architect: that is you. The owner made a project of the folder you worked in.)"));
        self.push_sessions();
        self.emit_projects();
        self.emit(json!({"t": "moved", "sid": sid, "cwd": d.to_string_lossy(), "project": pid}));
        let name = self.lock().projects.recs.get(&pid).map(|r| str_of(r, "name").to_string());
        Ok(json!({"ok": true, "pid": pid, "name": name}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// what git leaves out and what is only in the copy is named before the copy goes
    #[test]
    fn what_only_the_copy_has_is_named() {
        let cfg = Config::load(&|_| None);
        let d = std::env::temp_dir().join(format!("vabrik-place-{}", rand_hex(4)));
        let (folder, copy) = (d.join("a"), d.join("b"));
        for p in [&folder, &copy] {
            std::fs::create_dir_all(p.join("node_modules").join("x")).unwrap();
            std::fs::write(p.join(".gitignore"), ".env\nout/\nnode_modules/\n*.log\n").unwrap();
            std::fs::write(p.join("same.log"), "same").unwrap();
        }
        git(&cfg, &["init", "-q"], &copy).unwrap();
        std::fs::write(copy.join(".env"), "A=1").unwrap();
        std::fs::create_dir_all(copy.join("out").join("deep")).unwrap();
        std::fs::write(copy.join("out").join("deep").join("r.txt"), "result").unwrap();
        std::fs::write(copy.join("node_modules").join("x").join("i.js"), "").unwrap();
        assert_eq!(only_there(&cfg, &folder, &copy), [".env", "out/deep/r.txt"]);
        let _ = std::fs::remove_dir_all(&d);
    }
    /// git signs commits here, and cannot now: a chat's work is saved all the same
    #[test]
    fn a_chats_copy_is_saved_unsigned() {
        let d = crate::nodes::tests::Desk::new("C");
        let g = |a: &[&str]| git(&d.be.cfg, a, &d.dir.join("copy")).map(|o| String::from_utf8_lossy(&o).trim().to_string());
        std::fs::create_dir_all(d.dir.join("copy")).unwrap();
        for a in [&["init", "-q", "-b", "main"][..], &["config", "commit.gpgsign", "true"], &["config", "gpg.program", "no-such-program"]] {
            g(a).unwrap();
        }
        std::fs::write(d.dir.join("copy").join("a.txt"), "one").unwrap();
        d.be.copy_commit(&d.dir.join("copy"), "Work of a chat").unwrap();
        assert_eq!(g(&["log", "--format=%s"]).as_deref(), Ok("Work of a chat"));
    }
    #[test]
    fn a_test_command_is_guessed_from_what_is_there() {
        let d = std::env::temp_dir().join(format!("vabrik-place-{}", rand_hex(4)));
        std::fs::create_dir_all(d.join("tests")).unwrap();
        assert_eq!(test_guess(&d), None);
        std::fs::write(d.join("Makefile"), "all:\n\techo\ntest:\n\techo\n").unwrap();
        assert_eq!(test_guess(&d), Some("make test"));
        std::fs::write(d.join("tests").join("test_a.py"), "").unwrap();
        assert!(test_guess(&d).unwrap().contains("pytest"));
        std::fs::write(d.join("package.json"), r#"{"scripts": {"test": "echo \"Error: no test specified\" && exit 1"}}"#).unwrap();
        assert_eq!(test_guess(&d), None);
        std::fs::write(d.join("package.json"), r#"{"scripts": {"test": "vitest run"}}"#).unwrap();
        assert_eq!(test_guess(&d), Some("npm test"));
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        assert_eq!(test_guess(&d), Some("cargo test"));
        // a name leads nowhere but down
        std::fs::write(d.join("tests").join("a.txt"), "x").unwrap();
        assert!(below(&d, "tests/a.txt").is_ok() && below(&d, "").is_ok());
        let up = format!("../{}/Makefile", d.file_name().unwrap().to_string_lossy());
        for bad in [up.as_str(), "tests/../../x", "C:/Windows", "/etc", "\\\\pc\\x", "gone.txt"] {
            assert!(below(&d, bad).is_err(), "{}", bad);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
