// A project's tests run by themselves.
// When a worker is done, Vabrik runs the project's tests on its files (the owner's command, or the one finds.rs reads out of the folder).
// What fails goes back to the same worker, in the same talk, three times at most; only then does a judge look at the piece (judged.rs),
// and the merge queue tests it once more together with what else went in (mqueue.rs).
// Efficient means here: nothing runs twice on the same files, what was broken before is nobody's fault now, and a model reads the first
// thing that went wrong and never the whole output.
// No card is asked for it, in no mode. In a folder where Auto is not allowed (one that must stay on this PC) nothing found runs by itself:
// there only the owner's own command does.
use crate::chain::git;
use crate::core::{LiveKind, Shared};
use crate::finds::{find, Part};
use crate::freedom::Freedom;
use crate::projects::SubSpec;
use crate::testrun::exec_until;
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// how often the same worker is asked to put it right
pub const ROUNDS: u64 = 3;
/// a command that was found may take this long (the first build of a large project does)
const FOUND_S: u64 = 900;
const GET_S: u64 = 900;
/// from here on the architect hears that the tests are slow
const SLOW_MS: u64 = 60_000;
const SHOWN: usize = 2000;

/// what ran on which files: (state of the files + command) -> result
static KEPT: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);

/// the owner's switch "Test by itself"
pub fn on(rec: &Value) -> bool {
    rec["testing"] != json!("off")
}
pub fn found(rec: &Value) -> bool {
    rec["tests"]["by"] == json!("found")
}
/// did this piece come out of its tests broken?
pub fn red(s: &Value) -> bool {
    s["tested"]["state"] == json!("fail")
}

/// the last run for this task failed on something that was not broken before
pub fn failed_last(task: &Value) -> bool {
    task["tests"].as_array().and_then(|a| a.last()).is_some_and(|r| r["pass"] != json!(true) && r["before"] != json!(true))
}

#[derive(Clone, Debug)]
struct Conf {
    cmd: String,
    secs: u64,
    setup: Vec<(String, String)>,
    found: bool,
}
fn conf(rec: &Value) -> Option<Conf> {
    let (cmd, secs) = crate::testrun::test_conf(rec)?;
    let setup = rec["tests"]["setup"].as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_str()?.to_string(), x[1].as_str()?.to_string()))).collect();
    Some(Conf { cmd, secs, setup, found: found(rec) })
}

// ---------------------------------------------------------------- reading what a test run says
/// a line without its colours
fn plain(l: &str) -> String {
    let mut out = String::new();
    let mut it = l.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for c in it.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}
/// a test's name without the time it took
fn untimed(s: &str) -> String {
    let s = s.trim();
    let cut = |s: &str, open: char, close: char| match s.rfind(open) {
        Some(i) if s.ends_with(close) && s[i..].contains(|c: char| c.is_ascii_digit()) && s[i..].contains('s') => s[..i].trim_end().to_string(),
        _ => s.to_string(),
    };
    let s = cut(&cut(s, '(', ')'), '[', ']');
    match s.rsplit_once(' ') {
        Some((a, b)) if b.ends_with("ms") && b.trim_end_matches("ms").chars().all(|c| c.is_ascii_digit()) => a.trim_end().to_string(),
        _ => s,
    }
}
/// which tests failed, by the names their runner gives them. Empty: it cannot be told
pub fn failures(output: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in output.lines() {
        let l = plain(l);
        let t = l.trim();
        let name = if let Some(x) = t.strip_prefix("test ").and_then(|x| x.strip_suffix("... FAILED")) {
            Some(x.trim().to_string())
        } else if let Some(x) = t.strip_prefix("--- FAIL: ") {
            Some(untimed(x))
        } else if let Some(x) = t.strip_prefix("FAIL: ").or_else(|| t.strip_prefix("ERROR: ")) {
            Some(x.to_string())
        } else if let Some(x) = t.strip_prefix("FAILED ").or_else(|| t.strip_prefix("ERROR ")) {
            x.contains("::").then(|| x.split(" - ").next().unwrap_or(x).trim().to_string())
        } else if let Some(x) = t.strip_prefix("FAIL ") {
            Some(untimed(x))
        } else if let Some(x) = ["✕ ", "✗ ", "× ", "✘ "].iter().find_map(|m| t.strip_prefix(m)) {
            Some(untimed(x))
        } else if let Some(x) = t.strip_prefix("not ok ") {
            Some(x.trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '-').to_string())
        } else if let Some(x) = t.strip_prefix("Failed ") {
            t.ends_with(']').then(|| untimed(x))
        } else if t.starts_with("error[") || t.starts_with("error: ") || t.contains(": error ") {
            Some(t.to_string())
        } else {
            None
        };
        if let Some(n) = name.filter(|n| !n.is_empty()) {
            out.insert(n);
        }
    }
    out
}
/// the first thing that went wrong, and how the run ended
pub fn first(output: &str) -> String {
    let l: Vec<String> = output.lines().map(plain).collect();
    let strong = |t: &str| {
        t.starts_with("error[") || t.starts_with("error: ") || t.contains(": error ") || t.contains("panicked at") || t.starts_with("Traceback") || t.contains("AssertionError") || t.contains("SyntaxError") || t.starts_with("--- FAIL") || t.starts_with("● ")
            || t.starts_with("Error:") || t.starts_with("SCRIPT ERROR") || (t.starts_with("---- ") && t.ends_with(" stdout ----"))
    };
    let weak = |t: &str| {
        let u = t.to_lowercase();
        u.contains("fail") || u.contains("error") || t.starts_with("not ok") || ["✕", "✗", "×", "✘"].iter().any(|m| t.starts_with(m))
    };
    let at = l.iter().position(|x| strong(x.trim())).or_else(|| l.iter().position(|x| weak(x.trim())));
    let end = l.iter().rev().filter(|x| !x.trim().is_empty()).take(3).cloned().collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
    let Some(at) = at else {
        let n = output.chars().count();
        return l.join("\n").chars().skip(n.saturating_sub(SHOWN)).collect::<String>().trim().to_string();
    };
    let body: String = l[at.saturating_sub(2)..].join("\n").chars().take(SHOWN - 300).collect();
    let end: String = end.chars().take(300).collect();
    if body.contains(end.trim()) { body.trim().to_string() } else { format!("{}\n...\n{}", body.trim(), end) }
}
/// why a command says nothing about the project: its program is not here, or it found no tests
fn unusable(run: &Value) -> Option<&'static str> {
    if run["pass"] == json!(true) {
        return None;
    }
    let (out, exit) = (str_of(run, "output").to_lowercase(), run["exit"].as_i64());
    let has = |l: &[&str]| l.iter().any(|w| out.contains(w));
    if matches!(exit, Some(9009) | Some(127)) || has(&["is not recognized as an internal or external command", "command not found", "no module named pytest", "could not start the test command", "no such command", "was not found; run without arguments"]) || (exit.is_none() && run["timedOut"] != json!(true) && run["ms"] == json!(0)) {
        return Some("its program is not on this PC");
    }
    if (exit == Some(5) && has(&["no tests ran", "ran 0 tests"])) || has(&["no test files found", "no tests found", "no test specified", "no rule to make target", "missing script", "no matching tests"]) {
        return Some("it has no tests yet");
    }
    None
}
fn secs(ms: &Value) -> String {
    match ms.as_u64().unwrap_or(0) {
        m if m < 10_000 => format!("{:.1} s", m as f64 / 1000.0),
        m => format!("{} s", m / 1000),
    }
}

/// how it stands, for the owner
pub fn state(rec: &Value) -> String {
    let last = rec["testRuns"].as_array().and_then(|a| a.last()).map(|r| match (r["pass"] == json!(true), r["before"] == json!(true)) {
        (true, _) => format!(" Last run: passed, {}.", secs(&r["ms"])),
        (_, true) => " Last run: fails, as it did before the last piece.".into(),
        _ => " Last run: failed.".to_string(),
    });
    match crate::testrun::test_conf(rec) {
        Some((c, _)) if found(rec) => format!("Found in the folder: {}.{}", c, last.unwrap_or_default()),
        Some((c, _)) if rec["tests"]["by"] == json!("architect") => format!("Named by the architect: {}.{}", c, last.unwrap_or_default()),
        Some(_) => format!("Your own command is used.{}", last.unwrap_or_default()),
        None => match str_of(&rec["testsLook"], "why") {
            "" => "No tests found yet.".into(),
            w => format!("There are tests, but they do not run here: {}.", w.trim_end_matches('.')),
        },
    }
}

// ---------------------------------------------------------------- what the models are told
/// a worker, in its standing prompt
pub fn told_worker(rec: &Value, writes: bool) -> String {
    let how = "Tests you write are small and quick: each checks one thing that could really break, without waiting, without the network and without opening a window, and none repeats another.";
    match crate::testrun::test_conf(rec) {
        Some((cmd, _)) if on(rec) && writes => format!("\nTests: when you are done, Vabrik runs this project's tests on your files by itself (`{}`) and sends you what fails. You need not run the whole of them at the end; to see earlier how it stands, use run_tests. New behaviour gets a test, without asking anybody. {} Never bend a test to make it pass, and never report tests as passing that did not run.", cmd, how),
        Some((cmd, _)) => format!("\nTests: this project's test command is `{}`. Run it with your run_tests tool (Vabrik runs it in your folder; you cannot change it) before you report code work as done, and put its real result under Tests run. Never report tests as passing that you did not run.", cmd),
        None if on(rec) && writes => format!("\nTests: this project has none yet. If your work can be tested, write tests with it, without asking anybody, where this language keeps them: Vabrik finds them there and runs them by itself when you are done. {}", how),
        None => "\nTests: this project has no tests yet; if you could not run any, say so in your report.".into(),
    }
}
/// the architect and the dispatcher
pub fn told(rec: &Value) -> String {
    if !on(rec) {
        return "Tests: run_tests runs the project's test command (nobody but the owner can change it) in the project folder, or in a sub-agent's copy (sub) or a board task's (task), and records the result on the board task. When the project has a test command, sign_off is refused for a task whose latest run_tests (after its latest report) failed or never ran, unless you give untested_reason, which the owner sees. Never sign off on tests you only read or traced by hand.\n".into();
    }
    let has = match crate::testrun::test_conf(rec) {
        Some((c, _)) => format!("They are `{}`.", c),
        None => "There are none yet: let the first pieces of code bring small, quick tests with them, where the language keeps its tests, and Vabrik finds them.".into(),
    };
    format!("Tests run by themselves: Vabrik runs the project's tests on each finished piece of code, sends the worker what fails (up to {} times), and tests it again with everything else before it goes into the folder. {} You get the result with the report, so order no test runs, no testing role and no extra round for it; never ask the owner about tests. run_tests is there for when you want to know in between (sub or task: that copy). Tests stay quick: no waiting, no network, no window, nothing tested twice. sign_off is refused for a task whose tests fail, unless you give untested_reason, which the owner sees.\n", ROUNDS, has)
}

/// what failed is not known any more: the next time it is run again
pub fn forget_failed() {
    if let Some(k) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        k.retain(|_, r| r["pass"] == json!(true));
    }
}
/// does this command need the packages of a website? (one that the owner wrote: what was found says so itself)
fn by_node(cmd: &str) -> bool {
    cmd.split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| matches!(w.to_ascii_lowercase().as_str(), "npm" | "npx" | "pnpm" | "yarn" | "bun" | "bunx" | "node" | "vitest" | "jest" | "playwright" | "tsc" | "vite" | "eslint"))
}

impl Shared {
    fn kept(&self, key: &str) -> Option<Value> {
        KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(key).cloned()
    }
    fn keep(&self, key: &str, run: &Value) {
        let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        let k = k.get_or_insert_with(HashMap::new);
        if k.len() > 300 {
            k.clear();
        }
        k.insert(key.to_string(), run.clone());
    }
    /// the state of the files in a copy: git's own name for it
    fn files_now(&self, at: &Path) -> Option<String> {
        let c = crate::asis::as_is(&self.cfg, at).ok()?.commit;
        self.tree(at, &c)
    }
    fn tree(&self, at: &Path, commit: &str) -> Option<String> {
        let o = git(&self.cfg, &["rev-parse", &format!("{}^{{tree}}", commit)], at).ok()?;
        Some(String::from_utf8_lossy(&o).trim().to_string()).filter(|t| t.len() >= 40)
    }
    /// what lies there that git does not know (folders as one)
    fn loose(&self, at: &Path) -> BTreeSet<String> {
        git(&self.cfg, &["ls-files", "-z", "-o", "--exclude-standard", "--directory"], at).map(|o| o.split(|b| *b == 0).filter_map(|b| std::str::from_utf8(b).ok()).filter(|s| !s.is_empty()).map(String::from).collect()).unwrap_or_default()
    }

    /// the packages a website needs are there, or are fetched where nobody would be asked about it anyway. `like`: places of this project
    /// where somebody has fetched them already
    fn ready(&self, pid: &str, chat: &str, at: &Path, setup: &[(String, String)], like: &[PathBuf], stop: &dyn Fn() -> bool) -> Result<(), String> {
        for (cmd, file) in setup {
            let there = |d: &Path| d.join(file).parent().is_some_and(|p| p.join("node_modules").is_dir());
            if there(at) {
                continue;
            }
            if !like.iter().any(|d| there(d)) && self.free_here(pid, chat) < Freedom::Auto {
                return Err("its packages are not here yet".into());
            }
            let r = exec_until(&self.cfg, cmd, at, GET_S * 1000, &[("CI".into(), "true".into())], stop);
            if r["pass"] != json!(true) {
                return Err(format!("its packages could not be fetched: {}", crate::projects::one_line(&first(str_of(&r, "output")), 200)));
            }
        }
        Ok(())
    }
    /// what the chat that sent the piece out may do without a card
    pub(crate) fn free_here(&self, pid: &str, chat: &str) -> Freedom {
        let c = self.lock();
        let Some(r) = c.projects.recs.get(pid) else { return Freedom::Manual };
        let f = self.freedom_of(&c, Some(&LiveKind::Orch { pid: pid.into() }), chat);
        // (a project that stays on this PC asks before anything goes out, and fetching does)
        if crate::freedom::locked(&c.projects, pid) {
            return Freedom::Manual;
        }
        crate::freedom::holds(&self.cfg, Path::new(str_of(r, "folder")), false, f)
    }
    /// may what was found in this project's folder run by itself?
    fn may_find(&self, rec: &Value) -> bool {
        on(rec) && crate::freedom::no_auto(&self.cfg, Path::new(str_of(rec, "folder"))).is_none()
    }

    fn once(&self, cmd: &str, at: &Path, secs: u64, env: &[(String, String)], key: Option<&String>, stop: &dyn Fn() -> bool) -> Value {
        let k = key.map(|t| format!("{} {}", t, cmd));
        if let Some(mut r) = k.as_ref().and_then(|k| self.kept(k)) {
            r["again"] = json!(true);
            return r;
        }
        let mut e = vec![("CI".to_string(), "true".to_string())];
        e.extend(env.iter().cloned());
        let r = exec_until(&self.cfg, cmd, at, secs * 1000, &e, stop);
        if let Some(k) = k.filter(|_| r["stopped"] != json!(true)) {
            self.keep(&k, &r);
        }
        r
    }

    /// the project's tests on the files in `at`: how they are run, and what came of it. None: there are none, or none that run here
    fn tests_on(&self, pid: &str, chat: &str, at: &Path, key: Option<&String>, like: &[PathBuf], env: &[(String, String)], stop: &dyn Fn() -> bool) -> Option<(Conf, Value)> {
        let rec = self.lock().projects.recs.get(pid).cloned()?;
        let have = conf(&rec);
        if let Some(c) = have.as_ref().filter(|c| !c.found) {
            let mut c = c.clone();
            // (a new copy has no packages, and without them every piece would fail)
            if by_node(&c.cmd) && self.may_find(&rec) {
                c.setup = find(at).parts.iter().filter_map(|p| p.setup.clone()).collect();
            }
            let why = self.ready(pid, chat, at, &c.setup, like, stop).err();
            let mut r = self.once(&c.cmd, at, c.secs, env, key, stop);
            if let Some(w) = why.filter(|_| r["pass"] != json!(true)) {
                r["output"] = json!(format!("({})\n{}", w, str_of(&r, "output")));
            }
            return Some((c, r));
        }
        if !self.may_find(&rec) {
            // (the page says so, or it would look as if there were none)
            if on(&rec) && !find(at).is_empty() {
                self.not_run(pid, "", "in this folder Vabrik runs only a command you set yourself");
            }
            return None;
        }
        let ways = find(at);
        if ways.is_empty() {
            return None;
        }
        let mark = ways.mark();
        if let Some(c) = have.filter(|_| rec["tests"]["mark"] == json!(mark)) {
            if let Err(why) = self.ready(pid, chat, at, &c.setup, like, stop) {
                self.not_run(pid, &mark, &why);
                return None;
            }
            return Some((c.clone(), self.once(&c.cmd, at, c.secs, env, key, stop)));
        }
        // (tried before in this very way, and nothing of it runs here)
        if rec["testsLook"]["mark"] == json!(mark) && rec["testsLook"]["at"].as_u64().is_some_and(|t| now_ms().saturating_sub(t) < 6 * 60 * 60 * 1000) {
            return None;
        }
        let mut whys: Vec<String> = vec![];
        let mut attempt = |p: &Part| -> Option<(String, Value)> {
            if let Some(s) = &p.setup {
                if let Err(why) = self.ready(pid, chat, at, std::slice::from_ref(s), like, stop) {
                    whys.push(format!("{}: {}", p.from, why));
                    return None;
                }
            }
            for c in &p.cmds {
                let r = self.once(c, at, FOUND_S, env, key, stop);
                match unusable(&r) {
                    Some(w) => whys.push(format!("{}: {}", c, w)),
                    None => return Some((c.clone(), r)),
                }
            }
            None
        };
        // a script of the project's own that runs everything, else each part
        let mut got: Vec<(Part, String, Value)> = vec![];
        for p in &ways.scripts {
            if let Some((c, r)) = attempt(p) {
                got.push((p.clone(), c, r));
                break;
            }
        }
        if got.is_empty() {
            got = ways.parts.iter().filter_map(|p| attempt(p).map(|(c, r)| (p.clone(), c, r))).collect();
        }
        if stop() {
            return None;
        }
        if got.is_empty() {
            self.not_run(pid, &mark, &whys.join("; "));
            return None;
        }
        let cmd = got.iter().map(|g| g.1.as_str()).collect::<Vec<_>>().join(" && ");
        let setup: Vec<(String, String)> = got.iter().filter_map(|g| g.0.setup.clone()).collect();
        let bad = got.iter().find(|g| g.2["pass"] != json!(true)).map(|g| g.2.clone());
        let mut run = bad.unwrap_or_else(|| got[0].2.clone());
        run["ms"] = json!(got.iter().map(|g| g.2["ms"].as_u64().unwrap_or(0)).sum::<u64>());
        run["output"] = json!(crate::testrun::cap_output(&got.iter().map(|g| str_of(&g.2, "output")).collect::<Vec<_>>().join("\n")));
        let from: Vec<&str> = got.iter().map(|g| g.0.from.as_str()).collect();
        let mut t = json!({"cmd": cmd, "timeoutS": FOUND_S, "setAt": now_ms(), "by": "found", "from": from, "mark": mark, "setup": setup});
        let _ = self.with_proj(pid, |r| {
            // (the owner may have set one in the meantime)
            if r["tests"].is_null() || found(r) {
                if let Some(s) = r["tests"]["timeoutS"].as_u64() {
                    t["timeoutS"] = json!(s);
                }
                r["tests"] = t;
                r["testsLook"] = Value::Null;
            }
            Ok(())
        });
        if let Some(k) = key {
            self.keep(&format!("{} {}", k, cmd), &run);
        }
        Some((Conf { cmd, secs: FOUND_S, setup, found: true }, run))
    }
    fn not_run(&self, pid: &str, mark: &str, why: &str) {
        dlog(&format!("tests of {}: none run ({})", pid, crate::projects::one_line(why, 300)));
        let v = json!({"mark": mark, "at": now_ms(), "why": crate::projects::one_line(why, 300)});
        let _ = self.with_proj(pid, |r| {
            r["testsLook"] = v;
            Ok(())
        });
    }

    /// what failed is new, or was broken already before this piece (then it is not this worker's to repair)
    fn new_failures(&self, pid: &str, chat: &str, folder: &Path, base: &str, c: &Conf, now: &BTreeSet<String>, like: &[PathBuf], stop: &dyn Fn() -> bool) -> bool {
        let Some(tree) = self.tree(folder, base) else { return true };
        let key = format!("{} {}", tree, c.cmd);
        let was = match self.kept(&key) {
            Some(r) => r,
            None => {
                let path = self.cfg.state_dir.join("worktrees").join(pid).join(format!("before-{}", rand_hex(4)));
                let _ = std::fs::create_dir_all(path.parent().unwrap());
                if git(&self.cfg, &["worktree", "add", "-q", "--detach", &path.to_string_lossy(), base], folder).is_err() {
                    return true;
                }
                // (there were no tests then: whatever fails came with this piece)
                let r = if c.found && find(&path).is_empty() || self.ready(pid, chat, &path, &c.setup, like, stop).is_err() {
                    json!({"pass": true})
                } else {
                    self.once(&c.cmd, &path, c.secs, &[], Some(&tree), stop)
                };
                self.copy_remove(pid, folder, &path);
                r
            }
        };
        if was["pass"] == json!(true) || unusable(&was).is_some() {
            return true;
        }
        let before = failures(str_of(&was, "output"));
        now.iter().any(|n| !before.contains(n)) || (now.is_empty() != before.is_empty())
    }

    /// A worker says it is done: its tests. Some(text): that goes back to it, for something fails. `round`: how often it was sent back
    pub(crate) fn piece_tests(self: &Arc<Self>, sp: &SubSpec, id: &str, cwd: &Path, round: u64, stop: &dyn Fn() -> bool) -> Option<String> {
        let rec = self.lock().projects.recs.get(&sp.pid).cloned()?;
        if !on(&rec) || sp.of.is_some() || sp.folder.is_some() || crate::keeps::judges(str_of(&sp.role, "name")) {
            return None;
        }
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let s = self.find_sub(id).ok()?.1;
        let base = s["worktree"]["base"].as_str().map(String::from);
        let key = base.as_ref().and_then(|_| self.files_now(cwd));
        if let (Some(b), Some(k)) = (&base, &key) {
            // (words and pictures need no tests)
            let l = git(&self.cfg, &["diff", "--name-only", "-z", b, k], cwd).map(|o| String::from_utf8_lossy(&o).split('\0').filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>()).unwrap_or_default();
            if !l.iter().any(|p| crate::judged::is_code(p) || crate::finds::says_how(p)) {
                return None;
            }
        }
        self.sub_update(&sp.pid, id, |x| x["testing"] = json!(true));
        let had = base.as_ref().map(|_| self.loose(cwd));
        let got = self.tests_on(&sp.pid, &sp.parent, cwd, key.as_ref(), &[folder.clone()], &[], stop);
        // (what the run left behind is no part of the work)
        if let Some(had) = had {
            let made: Vec<String> = self.loose(cwd).difference(&had).cloned().collect();
            if !made.is_empty() {
                self.sub_update(&sp.pid, id, |x| {
                    let mut l: BTreeSet<String> = x["testMade"].as_array().into_iter().flatten().map(js_string).collect();
                    l.extend(made);
                    x["testMade"] = json!(l);
                });
            }
        }
        let end = |me: &Arc<Self>, v: Value| me.sub_update(&sp.pid, id, |x| {
            x["testing"] = Value::Null;
            x["tested"] = v;
        });
        let Some((c, mut run)) = got.filter(|(_, r)| r["stopped"] != json!(true) && !stop()) else {
            end(self, Value::Null);
            return None;
        };
        let out = str_of(&run, "output").to_string();
        let mut state = "pass";
        if run["pass"] != json!(true) {
            state = "fail";
            if let Some(b) = &base {
                if run["timedOut"] != json!(true) && !self.new_failures(&sp.pid, &sp.parent, &folder, b, &c, &failures(&out), &[folder.clone(), cwd.to_path_buf()], stop) {
                    state = "before";
                }
            }
        }
        for (k, v) in [("at", json!(now_ms())), ("cmd", json!(c.cmd)), ("cwd", json!(cwd.to_string_lossy())), ("by", json!("vabrik")), ("sub", json!(id)), ("task", json!(sp.board)), ("before", json!(state == "before"))] {
            run[k] = v;
        }
        self.record_test_run(&sp.pid, &run);
        let what = first(&out);
        let same = s["tested"]["what"] == json!(what) && round > 0;
        end(self, json!({"state": state, "round": round, "cmd": c.cmd, "ms": run["ms"], "at": now_ms(), "timedOut": run["timedOut"], "what": if state == "pass" { Value::Null } else { json!(what) }}));
        // (the same thing twice, or a run that never ends: asking again would only cost more)
        if state != "fail" || same || round >= self.test_rounds(sp) || (run["timedOut"] == json!(true) && round > 0) {
            return None;
        }
        // (what this run left behind goes now: the worker may write a file of that very name itself, and that one is its work)
        self.tests_tidy(&sp.pid, id, cwd);
        let how = if run["timedOut"] == json!(true) { format!("they did not end within {} s, so something in them waits or runs forever", c.secs) } else { format!("they fail ({})", secs(&run["ms"])) };
        Some(format!("Vabrik ran this project's tests on your files (`{}`): {}. The first thing that went wrong:\n```\n{}\n```\nPut the cause right in your folder. A test is changed only where the test itself is wrong, and then you say so. Vabrik runs them again by itself when you are done. Reply with what it was and what you changed.", c.cmd, how, what))
    }
    /// before a piece is written down: what the tests left in its copy goes
    pub(crate) fn tests_tidy(self: &Arc<Self>, pid: &str, id: &str, cwd: &Path) {
        let Ok((_, s)) = self.find_sub(id) else { return };
        let l: Vec<String> = s["testMade"].as_array().into_iter().flatten().map(js_string).collect();
        for c in l.chunks(100) {
            let mut a = vec!["clean", "-f", "-d", "-q", "--"];
            let own: Vec<String> = c.iter().map(|p| format!(":(literal){}", p.trim_end_matches('/'))).collect();
            a.extend(own.iter().map(String::as_str));
            let _ = git(&self.cfg, &a, cwd);
        }
        if !l.is_empty() {
            self.sub_update(pid, id, |x| x["testMade"] = Value::Null);
        }
    }
    /// what the architect reads about it; true: the piece stays out of the folder
    pub(crate) fn tested_say(&self, s: &Value) -> (String, bool) {
        let t = &s["tested"];
        let slow = if t["ms"].as_u64().unwrap_or(0) > SLOW_MS { " That is slow, and it runs for every piece: when it fits, have the slowest of them made quicker." } else { "" };
        match str_of(t, "state") {
            "pass" => (format!("(Tests: passed, {}, run by Vabrik{}.{})\n", secs(&t["ms"]), match t["round"].as_u64().unwrap_or(0) { 0 => String::new(), 1 => " after it put one thing right".into(), n => format!(" after it put things right {} times", n) }, slow), false),
            "before" => (format!("(Tests: they fail, but the same ones failed before this piece, so it does not wait for them. Have them put right as a task of their own.{} The first:\n{})\n", slow, str_of(t, "what")), false),
            "fail" => {
                let how = if s["board"].is_string() { format!(" with board_id \"{}\"", str_of(s, "board")) } else { String::new() };
                (format!("(Tests: they still FAIL after {} went back to it. The piece stays out of the folder. The first thing that goes wrong:\n{}\nTo have it put right, delegate to the {}{}: it goes on from these files.)\n", match t["round"].as_u64().unwrap_or(0) { 1 => "it".to_string(), n => format!("{} times it", n) }, str_of(t, "what"), str_of(s, "role"), how), true)
            }
            _ => (String::new(), false),
        }
    }

    /// the merge queue: the tests on a piece together with everything that is in the folder. None: there are none
    pub(crate) fn merged_tests(self: &Arc<Self>, pid: &str, sub: &str, at: &Path) -> Option<Value> {
        let rec = self.lock().projects.recs.get(pid).cloned()?;
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let key = self.tree(at, "HEAD");
        let (chat, copy) = self.find_sub(sub).map(|(_, s)| (str_of(&s, "parent").to_string(), PathBuf::from(str_of(&s["worktree"], "path")))).unwrap_or_default();
        let like: Vec<PathBuf> = [folder.clone(), copy].into_iter().filter(|p| !p.as_os_str().is_empty()).collect();
        // (what others wrote is built once for the whole project, not once for each piece)
        let env = if found(&rec) || rec["tests"].is_null() { vec![("CARGO_TARGET_DIR".to_string(), self.cfg.state_dir.join("worktrees").join(pid).join("_built").to_string_lossy().into_owned())] } else { vec![] };
        let (c, mut run) = self.tests_on(pid, &chat, at, key.as_ref(), &like, &env, &|| self.quitting.load(std::sync::atomic::Ordering::SeqCst))?;
        if run["pass"] != json!(true) && run["timedOut"] != json!(true) && run["stopped"] != json!(true) {
            let state = self.mq_item_for_sub(pid, sub).map(|i| str_of(&i, "applied_state").to_string()).unwrap_or_default();
            if !state.is_empty() && !self.new_failures(pid, &chat, &folder, &state, &c, &failures(str_of(&run, "output")), &like, &|| false) {
                run["pass"] = json!(true);
                run["before"] = json!(true);
            }
        }
        Some(run)
    }

    /// the owner's switch
    pub fn project_testing(self: &Arc<Self>, pid: &str, on: bool) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            r["testing"] = if on { Value::Null } else { json!("off") };
            // (what was found belongs to the switch; the owner's own command stays)
            if !on && found(r) {
                r["tests"] = Value::Null;
            }
            r["testsLook"] = Value::Null;
            Ok(())
        })?;
        self.write_roster_file(pid);
        self.project_get(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_what_failed() {
        let one = |t: &str, want: &[&str]| assert_eq!(failures(t).into_iter().collect::<Vec<_>>(), want.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{}", t);
        one("test a::b ... ok\ntest a::c ... FAILED\n", &["a::c"]);
        one("FAILED tests/test_a.py::test_x - assert 1 == 2\n1 failed", &["tests/test_a.py::test_x"]);
        one("--- FAIL: TestX (0.01s)\n    a_test.go:3: no", &["TestX"]);
        one("  \u{1b}[31m✕\u{1b}[39m adds (3 ms)\n  ✓ takes away (1 ms)", &["adds"]);
        one(" FAIL  src/a.test.ts > sum > adds", &["src/a.test.ts > sum > adds"]);
        one("ok 1 - a\nnot ok 2 - b", &["b"]);
        one("  Failed Shop.CartTests.Adds [12 ms]", &["Shop.CartTests.Adds"]);
        one("FAIL: test_x (t.T.test_x)", &["test_x (t.T.test_x)"]);
        one("error[E0425]: cannot find value `x`", &["error[E0425]: cannot find value `x`"]);
        one("all fine", &[]);
    }
    #[test]
    fn a_model_reads_the_first_thing_that_went_wrong() {
        let long: String = (0..4000).map(|n| format!("line {}\n", n)).collect();
        let t = first(&format!("{}test a ... FAILED\n\n---- a stdout ----\nthread 'a' panicked at src/lib.rs:7:5:\nleft: 1\n{}test result: FAILED. 0 passed; 1 failed", long, long));
        assert!(t.contains("src/lib.rs:7:5") && t.ends_with("1 failed") && t.chars().count() <= SHOWN + 20, "{}", t);
        assert!(!t.contains("line 3000\nline 3001\nline 3002\nline 3003\nline 3004\nline 3005\n"));
        assert_eq!(first("only this"), "only this");
    }
    #[test]
    fn what_says_nothing_about_the_project() {
        let r = |exit: i64, out: &str| json!({"pass": exit == 0, "exit": exit, "ms": 5, "output": out});
        assert_eq!(unusable(&r(0, "command not found")), None);
        assert!(unusable(&r(1, "'mvn' is not recognized as an internal or external command,")).is_some());
        assert!(unusable(&r(1, "python: No module named pytest")).is_some());
        assert!(unusable(&r(5, "no tests ran in 0.01s")).is_some());
        assert_eq!(unusable(&r(1, "1 failed, 3 passed")), None);
    }
    #[test]
    fn each_is_told_how_it_is() {
        let none = json!({});
        assert!(told_worker(&none, true).contains("without asking anybody") && !told_worker(&none, false).contains("without asking anybody"));
        let own = json!({"tests": {"cmd": "python check.py", "by": "owner"}});
        assert!(told_worker(&own, true).contains("`python check.py`") && told(&own).contains("`python check.py`"));
        let off = json!({"testing": "off", "tests": {"cmd": "python check.py"}});
        assert!(told_worker(&off, true).contains("Run it with your run_tests tool") && told(&off).starts_with("Tests: run_tests runs"));
    }
    #[test]
    fn an_own_command_of_a_website_gets_its_packages() {
        for c in ["npm test", "npx vitest run", "cd web && pnpm run check", "node --test"] {
            assert!(by_node(c), "{}", c);
        }
        for c in ["cargo test", "python -m pytest -q", "make nodes", "go test ./..."] {
            assert!(!by_node(c), "{}", c);
        }
    }
    #[test]
    fn what_failed_is_run_again_when_somebody_asks_for_it() {
        *KEPT.lock().unwrap() = Some([("good", true), ("bad", false)].into_iter().map(|(k, p)| (k.to_string(), json!({"pass": p}))).collect());
        forget_failed();
        let k = KEPT.lock().unwrap();
        assert!(k.as_ref().unwrap().contains_key("good") && !k.as_ref().unwrap().contains_key("bad"));
    }
    /// A run leaves a file, and what fails goes back to the worker, which then writes a file of that very name: that one is its work
    #[test]
    fn what_a_run_left_goes_before_the_worker_goes_on() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("made");
        let be = team(cfg, &repo);
        let at = worker(&be, &repo, "sub-1", &[("a.rs", "fn main() {}\n")]);
        be.with_proj(pid(), |r| {
            r["testing"] = Value::Null;
            r["tests"] = json!({"cmd": if cfg!(windows) { "echo x> report.txt & if exist a.rs exit 1" } else { "echo x > report.txt; test ! -e a.rs" }, "timeoutS": 60, "by": "owner"});
            Ok(())
        }).unwrap();
        let sp = SubSpec { pid: pid().into(), parent: "chat-1".into(), role: json!({"name": "coder"}), ..Default::default() };
        let back = be.piece_tests(&sp, "sub-1", &at, 0, &|| false);
        assert!(back.is_some_and(|t| t.contains("they fail")) && !at.join("report.txt").exists());
        std::fs::write(at.join("report.txt"), "mine\n").unwrap();
        be.tests_tidy(pid(), "sub-1", &at);
        assert!(at.join("report.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
