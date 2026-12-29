// The owner's Push (the window's button, or a device's: phonework.rs), and what is looked at before it: every line that the
// commits add which the other side does not have yet, not only the last state of the files. A key that was committed and taken
// out again still goes out with the older commit. The scan and its limits are those of a pull request (pulls.rs).
//   - git itself says what it would send (a dry run), so the look and the push cannot disagree about it;
//   - something found: nothing is sent, and the owner reads which file and what kind of thing, never the value. "Push anyway"
//     is a press of its own, and counts for exactly the commits that the question was about: a newer one is asked about again;
//   - a very large push is looked through for LOOK at most, and the owner is told that it was not all;
//   - a project whose folder must stay on this PC asks before every push, with the place it would go to (a device cannot open such
//     a project at all, and a pull request of it is refused).
use crate::chain::git;
use crate::core::Shared;
use crate::egress::{ENTROPY_DEFAULT, scan_text};
use crate::projects::one_line;
use crate::pulls::key_file;
use crate::util::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Stdio;
use std::sync::Mutex;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// how long a push is looked through at most
const LOOK: Duration = Duration::from_secs(20);
/// added text is scanned in pieces of about this size
const PIECE: usize = 1 << 20;
/// as many things as a pull request names
const SECRETS: usize = 6;
const KEY_FILES: usize = 4;

/// a place that holds what looks like a secret. The value itself stays in here
#[derive(Clone)]
struct Found {
    file: String,
    kind: &'static str,
    /// it is no longer in that file, only in an older commit
    old: bool,
    value: String,
}
#[derive(Clone, Default)]
struct Look {
    found: Vec<Found>,
    key_files: Vec<String>,
    files: Vec<String>,
    commits: usize,
    /// letters that were looked at
    bytes: u64,
    /// everything was looked at
    whole: bool,
    /// it stopped because enough was found
    enough: bool,
    /// git could not tell all of it
    failed: bool,
    /// the project's folder is one whose material stays on this PC, and the push would go to this place
    leaves: Option<String>,
}
impl Look {
    fn clean(&self) -> bool {
        self.whole && self.found.is_empty() && self.key_files.is_empty() && self.leaves.is_none()
    }
    /// the question to the owner
    fn ask(&self) -> String {
        let mut l: Vec<String> = self
            .found
            .iter()
            .map(|f| format!("{} holds what looks like a secret ({}){}", f.file, f.kind, if f.old { "; it is not in that file any more, but an older commit still has it" } else { "" }))
            .collect();
        l.extend(self.key_files.iter().map(|f| format!("{} is a kind of file that holds keys", f)));
        let mut t = "Nothing was sent.".to_string();
        if let Some(to) = &self.leaves {
            t.push_str(&format!(" This project's material is meant to stay on this PC, and this push would send it to {}.", to));
        }
        if !l.is_empty() {
            t.push_str(&format!(" What would go out: {}.", l.join(". ")));
        }
        if self.enough {
            t.push_str(" There may be more.");
        } else if self.failed {
            t.push_str(" git could not show all of what would go out, so it was not looked through completely for secrets.");
        } else if !self.whole {
            t.push_str(" This push is very large: it was not looked through completely for secrets.");
        }
        t
    }
}

/// where the reader is in what git tells
#[derive(PartialEq)]
enum At {
    Between,
    Message,
    Head,
    Lines,
}
struct Reader<'a> {
    token: &'a str,
    until: Instant,
    at: At,
    file: String,
    gone: bool,
    /// a merge shows a sign for each parent
    signs: usize,
    text: String,
    /// this file is no text, or text of two bytes a letter (as Windows' own programs write it)
    binary: Option<bool>,
    wide: bool,
    seen: HashSet<String>,
    out: Look,
}
impl Reader<'_> {
    fn stop(&self) -> bool {
        self.out.enough || Instant::now() >= self.until
    }
    fn scan(&mut self) {
        let t = std::mem::take(&mut self.text);
        if t.is_empty() || self.binary == Some(true) || self.stop() {
            return;
        }
        self.out.bytes += t.len() as u64;
        for h in scan_text(&t, ENTROPY_DEFAULT) {
            if self.out.found.iter().any(|f| f.file == self.file && f.kind == h.label) {
                continue;
            }
            if self.out.found.len() == SECRETS {
                self.out.enough = true;
                return;
            }
            self.out.found.push(Found { file: self.file.clone(), kind: h.label, old: false, value: h.text });
        }
    }
    fn add(&mut self, l: &[u8]) {
        if self.at == At::Lines {
            if self.binary.is_none() {
                self.wide = l.starts_with(&[0xff, 0xfe]) || l.starts_with(&[0xfe, 0xff]);
                self.binary = Some(false);
            }
            if !self.wide && l.contains(&0) {
                self.binary = Some(true);
            }
            if self.binary == Some(true) {
                self.text.clear();
                return;
            }
        }
        let narrow: Vec<u8>;
        let l = if self.wide {
            narrow = l.iter().copied().filter(|b| *b != 0).collect();
            &narrow[..]
        } else {
            l
        };
        // (one endless line goes in pieces that overlap, so that the time limit holds there too)
        for from in (0..l.len()).step_by(PIECE) {
            self.text.push_str(&String::from_utf8_lossy(&l[from.saturating_sub(4096)..(from + PIECE).min(l.len())]));
            if self.text.len() >= PIECE {
                self.scan();
            }
        }
    }
    /// the file (or the message) is over
    fn end(&mut self) {
        self.scan();
        if matches!(self.at, At::Head | At::Lines) && !self.gone && !self.file.is_empty() && self.seen.insert(self.file.clone()) {
            if key_file(&self.file) && self.out.key_files.len() < KEY_FILES {
                self.out.key_files.push(self.file.clone());
            }
            self.out.files.push(self.file.clone());
        }
        (self.binary, self.wide, self.gone, self.signs) = (None, false, false, 1);
        self.at = At::Between;
    }
    fn line(&mut self, l: &[u8]) {
        if let Some(r) = l.strip_prefix(self.token.as_bytes()) {
            self.end();
            let r = String::from_utf8_lossy(r).trim().to_string();
            if r != "end" {
                self.out.commits += 1;
                self.file = format!("the message of commit {}", r.chars().take(8).collect::<String>());
                self.at = At::Message;
            }
            return;
        }
        if self.at == At::Message {
            return self.add(l);
        }
        let name = |b: &[u8]| {
            let t = String::from_utf8_lossy(b).trim_end().trim_matches('"').to_string();
            t.strip_prefix("b/").map(String::from).unwrap_or(t)
        };
        // (in the lines of a file each begins with a sign, so none of these can be one)
        if let Some(r) = l.strip_prefix(b"diff --git ") {
            self.end();
            let t = String::from_utf8_lossy(r).into_owned();
            self.file = t.rfind(" b/").or_else(|| t.rfind(" \"b/")).map(|i| name(t[i + 1..].trim_start_matches('"').as_bytes())).unwrap_or_default();
            self.at = At::Head;
        } else if let Some(r) = l.strip_prefix(b"diff --cc ").or_else(|| l.strip_prefix(b"diff --combined ")) {
            self.end();
            self.file = name(r);
            self.at = At::Head;
        } else if l.starts_with(b"@@") && self.at != At::Between {
            self.signs = l.iter().take_while(|b| **b == b'@').count() - 1;
            self.at = At::Lines;
        } else if self.at == At::Head {
            if l.starts_with(b"deleted file mode") {
                self.gone = true;
            } else if let Some(r) = l.strip_prefix(b"+++ ").filter(|r| !r.starts_with(b"/dev/null")) {
                self.file = name(r);
            }
        } else if self.at == At::Lines && l.len() >= self.signs && l[..self.signs].iter().all(|b| *b == b'+') {
            // (in a merge: what neither side had. The rest is in the commits that were merged)
            self.add(&l[self.signs..]);
        }
    }
}

/// looks through what `tips` have and neither `had` nor a branch of `remote`, as this PC knows it, has
fn look(cfg: &Config, dir: &Path, tips: &[String], had: &[String], remote: &str, limit: Duration) -> Result<Look, String> {
    let token = format!("commit-{}", rand_hex(16));
    let format = format!("--format=tformat:{} %H%n%B%n{} end", token, token);
    let of = format!("--remotes={}", remote);
    let mut cmd = std::process::Command::new(&cfg.git);
    // (whatever the owner's or the repository's settings say: every line as text, with its file's name, and nothing from outside git)
    cmd.args(["--no-replace-objects", "-c", "core.quotepath=off", "-c", "log.showRoot=true", "-c", "log.showSignature=false", "log", &format, "-p", "--cc", "-U0", "-M", "--text"])
        .args(["--no-color", "--no-ext-diff", "--no-textconv", "--no-relative", "--no-notes", "--submodule=short", "--src-prefix=a/", "--dst-prefix=b/"])
        .args(tips)
        .arg("--not")
        .args(had)
        .arg(&of)
        .arg("--")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    apply_clean_env(&mut cmd, cfg);
    let mut child = hidden(&mut cmd).spawn().map_err(|e| e.to_string())?;
    let (pid, until) = (child.id(), Instant::now() + limit);
    let mut r = BufReader::with_capacity(1 << 16, child.stdout.take().ok_or("git gives nothing")?);
    // (git may be silent for long: its end is what wakes the reader up)
    let (over, wait) = channel::<()>();
    std::thread::spawn(move || {
        if wait.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
            kill_tree(pid);
        }
    });
    let mut x = Reader { token: &token, until, at: At::Between, file: String::new(), gone: false, signs: 1, text: String::new(), binary: None, wide: false, seen: HashSet::new(), out: Look::default() };
    let mut l = vec![];
    let mut all = false;
    while !x.stop() {
        l.clear();
        match r.read_until(b'\n', &mut l) {
            Ok(0) => {
                all = true;
                break;
            }
            Ok(_) => x.line(&l),
            Err(_) => break,
        }
    }
    if all {
        x.end();
        all = !x.stop();
    }
    drop(over);
    if !all {
        kill_tree(pid);
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    let mut out = x.out;
    (out.whole, out.failed) = (all && ok, all && !ok);
    for f in out.found.iter_mut() {
        // (its name alone could hold it)
        if !scan_text(&f.file, ENTROPY_DEFAULT).is_empty() {
            f.file = "a file whose name holds it too".into();
        } else if !f.file.starts_with("the message of commit ") {
            let still = |t: &String| match git(cfg, &["cat-file", "blob", &format!("{}:{}", t, f.file)], dir) {
                Ok(b) => String::from_utf8_lossy(&b).replace('\0', "").contains(&f.value),
                Err(e) => e.contains("maxBuffer"),
            };
            f.old = !tips.iter().any(still);
        }
    }
    out.key_files.retain(|f| !out.found.iter().any(|x| x.file == *f));
    Ok(out)
}

/// a push that waits for the owner's answer
struct Asked {
    what: String,
    text: String,
    look: Look,
}
static ASKED: Mutex<Option<HashMap<String, Asked>>> = Mutex::new(None);
fn asked<T>(f: impl FnOnce(&mut HashMap<String, Asked>) -> T) -> T {
    f(ASKED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// what git's dry run says it would send: (the branch or tag here, what the other side has of it)
fn plan(out: &str) -> Vec<(String, Option<String>)> {
    out.lines()
        .filter_map(|l| {
            let mut p = l.split('\t');
            let (flag, refs, sum) = (p.next()?, p.next()?, p.next()?);
            let from = refs.split(':').next().filter(|f| !f.is_empty())?;
            matches!(flag, " " | "*" | "+").then(|| (from.to_string(), sum.split_once("..").map(|x| x.0.to_string())))
        })
        .collect()
}

impl Shared {
    /// the owner's Push button: to the branch's upstream, else origin with the same branch name. Ok({"ask": text}) = something in
    /// it wants the owner's look first, and nothing left this PC; `anyway` = the owner read that and sends it all the same
    pub fn project_push(&self, pid: &str, anyway: bool) -> Result<Value, String> {
        let folder = self.lock().projects.recs.get(pid).map(|r| str_of(r, "folder").to_string()).ok_or("unknown project")?;
        self.push_from(pid, pid, Path::new(&folder), anyway)
    }
    /// the same for any folder. `key`: whose question it is when one is asked; `pid`: the record that says what was sent
    pub(crate) fn push_from(&self, key: &str, pid: &str, dir: &Path, anyway: bool) -> Result<Value, String> {
        let dir = dir.to_path_buf();
        if !self.git_top(&dir) {
            return Err("This folder is not a git repository.".into());
        }
        let say = |a: &[&str]| git(&self.cfg, a, &dir).map(|o| String::from_utf8_lossy(&o).trim().to_string());
        let br = say(&["symbolic-ref", "--short", "HEAD"]);
        let up = say(&["rev-parse", "--abbrev-ref", "@{u}"]).is_ok();
        let to: Vec<String> = if up { vec![] } else { vec!["origin".into(), br.clone()?] };
        // (git can be set to send the commits of submodules along: those are not looked through, so they are the owner's own to push first)
        let along = |k: &str, v: &[&str]| say(&["config", "--get", k]).is_ok_and(|x| v.contains(&x.to_lowercase().as_str()));
        let sub: &[&str] = if along("push.recurseSubmodules", &["on-demand", "only"]) || along("submodule.recurse", &["true", "yes", "on", "1"]) { &["--recurse-submodules=check"] } else { &[] };
        let push = |more: &[&str]| self.git_net(&dir, &[&["push"][..], sub, more, &to.iter().map(|s| s.as_str()).collect::<Vec<_>>()].concat());
        let first = match push(&["--dry-run", "--porcelain", "--no-verify"]) {
            Ok(o) => String::from_utf8_lossy(&o).into_owned(),
            // (once more for the reason in words, which --porcelain keeps elsewhere)
            Err(e) => return Err(push(&["--dry-run", "--no-verify"]).err().unwrap_or(e)),
        };
        let mut tips: Vec<(String, String)> = vec![];
        let mut had = vec![];
        for (from, old) in plan(&first) {
            let at = say(&["rev-parse", "--verify", "-q", &format!("{}^{{commit}}", from)]).map_err(|_| format!("Nothing was sent: {} is not a commit that can be looked through.", from))?;
            tips.push((from, at));
            had.extend(old.and_then(|o| say(&["rev-parse", "--verify", "-q", &format!("{}^{{commit}}", o)]).ok()));
        }
        let remote = br.as_ref().ok().filter(|_| up).and_then(|b| say(&["for-each-ref", "--format=%(push:remotename)", &format!("refs/heads/{}", b)]).ok()).filter(|r| !r.is_empty()).unwrap_or("origin".into());
        let shas: Vec<String> = tips.iter().map(|t| t.1.clone()).collect();
        // (the answer to the question is for these commits and this place; git leaves a sign-in out of the address it names)
        let to = first.lines().find_map(|l| l.strip_prefix("To ")).unwrap_or("").trim();
        let place = crate::pulls::remote_of(to).map(|r| format!("{}/{}", r.host, r.slug)).unwrap_or(if to.is_empty() { remote.clone() } else { one_line(to, 200) });
        let what = format!("{} {}", to, shas.join(" "));
        let known = if anyway { asked(|m| m.get(key).filter(|a| a.what == what).map(|a| a.look.clone())) } else { None };
        let (l, after) = match known {
            Some(l) => (l, true),
            None if shas.is_empty() => (Look { whole: true, ..Default::default() }, false),
            None => (Look { leaves: self.forced_local(&dir).then(|| place.clone()), ..look(&self.cfg, &dir, &shas, &had, &remote, LOOK)? }, false),
        };
        if !after && !l.clean() {
            let text = l.ask();
            asked(|m| m.insert(key.to_string(), Asked { what, text: text.clone(), look: l }));
            self.emit(json!({"t": "git_changed", "pid": pid}));
            return Ok(json!({"ask": text}));
        }
        if tips.iter().any(|(from, at)| say(&["rev-parse", "--verify", "-q", &format!("{}^{{commit}}", from)]).as_ref() != Ok(at)) {
            return Err("Nothing was sent: a new commit came in meanwhile. Push again.".into());
        }
        push(if up { &["-q"] } else { &["-q", "-u"] })?;
        asked(|m| m.remove(key));
        if !shas.is_empty() {
            let text = format!("{} commit{}", l.commits, if l.commits == 1 { "" } else { "s" });
            let mut hits: Vec<Value> = l.found.iter().map(|f| json!({"label": f.kind, "masked": "not shown", "where": if f.old { format!("{}, an older commit", f.file) } else { f.file.clone() }})).collect();
            hits.extend(l.key_files.iter().map(|f| json!({"label": "a kind of file that holds keys", "masked": basename(f), "where": f})));
            let files = l.files.iter().take(200).map(|f| json!({"path": f})).collect();
            let note = format!("pushed by you{}{}", if after { ", after the question" } else { "" }, if l.whole { "" } else { "; not looked through completely" }) + if l.leaves.is_some() { "; the folder is one that stays on this PC" } else { "" };
            self.egress_log(pid, None, None, "owner", "host", &format!("{} {}", place, br.unwrap_or_default()).trim().to_string(), "push", &text, l.bytes, files, hits, if after { "sent anyway" } else { "sent" }, &note);
        }
        self.emit(json!({"t": "git_changed", "pid": pid}));
        Ok(json!({"ok": true, "anyway": after}))
    }
    /// the question of a push that waits for its answer, as long as no newer commit has come
    pub(crate) fn push_asked(&self, key: &str, dir: &Path) -> Value {
        let head = git(&self.cfg, &["rev-parse", "HEAD"], dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
        asked(|m| m.get(key).filter(|a| !head.is_empty() && a.what.contains(&head)).map(|a| json!(a.text))).unwrap_or(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::egress::mask;

    struct Repo(PathBuf, Config);
    impl Repo {
        fn new() -> Repo {
            let d = std::env::temp_dir().join(format!("od-push-{}", rand_hex(6)));
            std::fs::create_dir_all(&d).unwrap();
            let r = Repo(d, Config::from_env());
            r.git(&["init", "-q", "-b", "main"]);
            r
        }
        fn git(&self, a: &[&str]) -> String {
            let a = [&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"][..], a].concat();
            String::from_utf8_lossy(&git(&self.1, &a, &self.0).unwrap()).trim().to_string()
        }
        fn put(&self, f: &str, b: &[u8]) -> &Repo {
            let p = self.0.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
            self
        }
        fn commit(&self, m: &str) -> String {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "--allow-empty", "-m", m]);
            self.git(&["rev-parse", "HEAD"])
        }
        fn look(&self, had: &[&str]) -> Look {
            self.within(had, Duration::from_secs(60))
        }
        fn within(&self, had: &[&str], t: Duration) -> Look {
            look(&self.1, &self.0, &[self.git(&["rev-parse", "HEAD"])], &had.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "origin", t).unwrap()
        }
    }
    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    // (put together here, so that no scan of this file finds them)
    fn key(n: char) -> String {
        format!("ghp_{}{}", "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3z", n)
    }
    fn places(l: &Look) -> Vec<(&str, bool)> {
        l.found.iter().map(|f| (f.file.as_str(), f.old)).collect()
    }

    #[test]
    fn a_key_that_was_taken_out_again_is_found_in_the_older_commit() {
        let r = Repo::new();
        let first = r.put("a.txt", b"one\n").commit("first");
        r.put("conf/dev file.txt", format!("x\ntoken = {}\n", key('1')).as_bytes()).commit("work");
        r.put("conf/dev file.txt", b"x\n").put("b.txt", format!("t {}\n", key('2')).as_bytes()).commit("more");
        let l = r.look(&[]);
        assert_eq!((places(&l), l.commits, l.whole), (vec![("b.txt", false), ("conf/dev file.txt", true)], 3, true));
        // the question names the file and the kind, never the value or a part of it
        let t = l.ask();
        assert!(t.starts_with("Nothing was sent.") && t.contains("conf/dev file.txt holds what looks like a secret (GitHub token); it is not in that file any more"), "{}", t);
        assert!(!t.contains("ghp_") && !t.contains(&mask(&key('1'))), "{}", t);
        // what the other side has is not looked at again, by its commit or by the branch this PC knows of it
        let mid = r.git(&["rev-parse", "HEAD~1"]);
        assert_eq!(places(&r.look(&[&mid])), [("b.txt", false)]);
        r.git(&["update-ref", "refs/remotes/origin/work", "HEAD"]);
        assert!(r.look(&[]).clean() && r.look(&[&first]).commits == 0);
        // another remote's branch says nothing about this one
        r.git(&["update-ref", "-d", "refs/remotes/origin/work"]);
        r.git(&["update-ref", "refs/remotes/backup/main", "HEAD"]);
        assert_eq!(r.look(&[]).found.len(), 2);
    }

    #[test]
    fn nothing_hides_a_key_and_nothing_harmless_is_asked_about() {
        let r = Repo::new();
        let k = key('3');
        // settings and attributes that would keep lines or names out of a diff
        for (n, v) in [("diff.noprefix", "true"), ("diff.relative", "true"), ("log.showRoot", "false"), ("diff.external", "nothing-here"), ("color.ui", "always"), ("log.showSignature", "true")] {
            r.git(&["config", n, v]);
        }
        let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(format!("key {}\r\n", k).encode_utf16().flat_map(|c| c.to_le_bytes())).collect();
        r.put(".gitattributes", b"*.dat -diff\n*.txt binary\n").put("x.dat", k.as_bytes()).put("w.log", &wide).put("p.png", &[b"\x89PNG\0\n", k.as_bytes()].concat()).put(".env", b"A=1\n").put("a.pem.example", b"none\n");
        r.commit("first");
        let l = r.look(&[]);
        assert_eq!((places(&l), &l.key_files), (vec![("w.log", false), ("x.dat", false)], &vec![".env".to_string()]));
        // a line that looks like the head of a file, a commit's message, and a merge that adds a key of its own
        let r = Repo::new();
        let base = r.put("a.txt", b"one\n").commit("first");
        r.put("a.txt", format!("one\n++ b/other.txt\ndiff --git a/z b/z\n{}\n", k).as_bytes()).commit(&format!("told: {}", k));
        let l = r.look(&[&base]);
        assert!(places(&l).len() == 2 && places(&l)[0].0.starts_with("the message of commit ") && places(&l)[1].0 == "a.txt", "{:?}", places(&l));
        let r = Repo::new();
        r.put("a.txt", b"one\n").commit("first");
        r.git(&["checkout", "-q", "-b", "side"]);
        let theirs = r.put("a.txt", format!("side {}\n", k).as_bytes()).commit("side");
        r.git(&["checkout", "-q", "main"]);
        let ours = r.put("a.txt", b"main\n").commit("main");
        let _ = git(&r.1, &["-c", "user.name=t", "-c", "user.email=t@t", "merge", "-q", "side"], &r.0);
        r.put("a.txt", format!("main\nside {}\n", k).as_bytes()).commit("both");
        assert!(r.look(&[&theirs, &ours]).clean(), "what the merged side has already is not asked about");
        r.put("a.txt", b"main\n").commit("calm");
        let calm = r.git(&["rev-parse", "HEAD"]);
        r.git(&["checkout", "-q", "-b", "two"]);
        r.put("a.txt", b"two\n").commit("two");
        r.git(&["checkout", "-q", "main"]);
        r.put("a.txt", b"three\n").commit("three");
        let _ = git(&r.1, &["-c", "user.name=t", "-c", "user.email=t@t", "merge", "-q", "two"], &r.0);
        r.put("a.txt", format!("new in the merge {}\n", k).as_bytes()).commit("merged");
        assert_eq!(places(&r.look(&[&calm])), [("a.txt", false)]);
    }

    #[test]
    fn a_large_push_ends_in_time_and_says_so() {
        let r = Repo::new();
        let line = "a line of an ordinary text, with nothing in it\n".repeat(20_000);
        for i in 0..12 {
            r.put(&format!("f{}.txt", i), format!("{}{}", i, line).as_bytes());
        }
        // (one line without an end, as a packed program has)
        r.put("one.js", "var a=1;".repeat(900_000).as_bytes());
        r.commit("much");
        let t0 = Instant::now();
        let l = r.within(&[], Duration::from_millis(60));
        // (`whole` says that the limit cut it off. How long git itself takes to start and end is up to the PC: 10 s were not enough on a
        // busy one, 25 Dec 2026)
        assert!(!l.whole && !l.clean() && t0.elapsed() < Duration::from_secs(40), "{} {:?}", l.whole, t0.elapsed());
        assert!(l.ask().contains("not looked through completely"), "{}", l.ask());
        // what git cannot show is not passed as clean, and is not called large
        let l = look(&r.1, &r.0, &["1".repeat(40)], &[], "origin", Duration::from_secs(60)).unwrap();
        assert!(!l.clean() && l.ask().contains("git could not show all"), "{}", l.ask());
        // many places: it stops, and says that there may be more
        let r = Repo::new();
        for i in 0..9 {
            r.put(&format!("k{}.txt", i), key(char::from(b'0' + i)).as_bytes());
        }
        r.commit("keys");
        let l = r.look(&[]);
        assert!(l.found.len() == SECRETS && l.enough && l.ask().ends_with("There may be more."), "{}", l.ask());
    }

    #[test]
    fn what_git_would_send_is_read_from_its_dry_run() {
        let t = "To https://example.com/r.git\n \trefs/heads/main:refs/heads/main\t1a2b3c4..5d6e7f8\n*\trefs/heads/x:refs/heads/x\t[new branch]\n+\trefs/heads/y:refs/heads/y\t1111111...2222222 (forced update)\n=\trefs/heads/z:refs/heads/z\t[up to date]\n-\t:refs/heads/old\t[deleted]\nDone\n";
        let v = plan(t);
        assert_eq!(v, [("refs/heads/main".into(), Some("1a2b3c4".into())), ("refs/heads/x".into(), None), ("refs/heads/y".into(), Some("1111111".into()))]);
    }
}
