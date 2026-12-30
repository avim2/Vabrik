// Points to go back to: what the files of a chat's folder were before each message of the owner's (28 Dec 2026, on going back with
// the chat and the files: "needed"). They are kept by a git of Vabrik's own, one for each folder, in state\points: the owner's own
// repository is never touched, and a folder that is none has points as well.
//
//   taken      before a message goes to a model that may change files, and again when its answer is done, so that it can be told
//              what this answer changed and what somebody else changed since
//   left out   what the folder's .gitignore names, folders that programs fill by themselves (node_modules, .venv, ...), files above
//              ONE, another repository inside the folder, whatever a link leads to, and Vabrik's own state
//   too large  a folder with more than FILES files or BYTES has no points, and the view says so
//   how long   KEEP points of a chat, at most DAYS days; they go with the chat
//
// Going back writes and deletes files in the owner's folder. So: only on the owner's press, never by a model; the files are named
// first; a point of the present is taken before, for "Undo"; and afterwards the folder is looked at again, so that a file that could
// not be put back is told.
use crate::core::{LiveKind, Shared};
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const FILES: usize = 20_000;
const BYTES: u64 = 400 << 20;
/// a larger file is left out
const ONE: u64 = 8 << 20;
const KEEP: usize = 40;
const DAYS: u64 = 14;
/// what one look may cost
const WAIT: Duration = Duration::from_secs(20);
/// what is shown of one answer's changes, in letters
const SHOWN: usize = 400_000;

/// filled by programs, not by people
pub(crate) const NOT: &str = "node_modules/\n.venv/\nvenv/\n__pycache__/\n.gradle/\n.vs/\n.next/\n.cache/\ntarget/debug/\ntarget/release/\n*.pyc\n~$*\n";

/// one folder's points
struct Store {
    dir: PathBuf,
    work: PathBuf,
    git: PathBuf,
    env: Vec<(String, String)>,
    skip: Vec<String>,
}
/// one at a time in a folder: two chats may work in it
fn turn_of(dir: &Path) -> Arc<Mutex<()>> {
    static ALL: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    ALL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).entry(dir.to_path_buf()).or_default().clone()
}
/// is every folder on the way to this file a real one?
pub(crate) fn straight(work: &Path, rel: &str, known: &mut HashMap<PathBuf, bool>) -> bool {
    let Some(up) = Path::new(rel).parent() else { return false };
    let mut at = work.to_path_buf();
    for c in up.components() {
        let std::path::Component::Normal(n) = c else { return false };
        at.push(n);
        let ok = *known.entry(at.clone()).or_insert_with(|| std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_dir()));
        if !ok {
            return false;
        }
    }
    true
}
/// a name with letters and numbers only
pub(crate) fn name_of(folder: &Path) -> String {
    use sha2::Digest;
    let p = normalize(folder).to_string_lossy().into_owned();
    // (two spellings of one folder are one folder on Windows, and two on Linux)
    let p = if cfg!(windows) { p.to_lowercase() } else { p };
    sha2::Sha256::digest(p.as_bytes()).iter().take(12).map(|b| format!("{:02x}", b)).collect()
}

impl Store {
    fn of(cfg: &Config, folder: &Path) -> Result<Store, String> {
        if !folder.is_dir() {
            return Err("The folder is not there any more.".into());
        }
        let work = normalize(folder);
        // a drive or the owner's whole home is no folder one works in
        if work.parent().is_none() || crate::os::home().is_some_and(|h| same_path(&h, &work)) {
            return Err(LARGE.into());
        }
        let skip = [&cfg.state_dir, &cfg.sessions_dir, &cfg.logs_dir]
            .iter()
            .filter_map(|p| normalize(p).strip_prefix(&work).ok().map(|r| r.to_string_lossy().replace('\\', "/")))
            .filter(|r| !r.is_empty())
            .collect();
        let s = Store { dir: cfg.state_dir.join("points").join(name_of(&work)), work, git: PathBuf::from(&cfg.git), env: clean_env(cfg).into_iter().filter(|(k, _)| !k.to_uppercase().starts_with("GIT_")).collect(), skip };
        if !s.dir.join("HEAD").is_file() {
            std::fs::create_dir_all(&s.dir).map_err(|e| e.to_string())?;
            s.run(&["init", "-q", "--bare", "."], &[], b"", true)?;
        }
        let info = s.dir.join("info");
        let _ = std::fs::create_dir_all(&info);
        let own: String = s.skip.iter().map(|r| format!("/{}/\n", r)).collect();
        // (files are kept byte for byte: no other line ends, no filters of the folder's own .gitattributes)
        for (f, t) in [("exclude", format!("{}{}", NOT, own)), ("attributes", "* -text -filter -ident -working-tree-encoding\n".into())] {
            if std::fs::read_to_string(info.join(f)).ok().as_deref() != Some(&t) {
                std::fs::write(info.join(f), t).map_err(|e| e.to_string())?;
            }
        }
        // what the owner's own repository holds already need not be kept a second time; it is only read
        if let Some(o) = [s.work.join(".git").join("objects")].into_iter().find(|p| p.is_dir()) {
            let t = format!("{}\n", o.to_string_lossy().replace('\\', "/"));
            let f = s.dir.join("objects").join("info").join("alternates");
            if std::fs::read_to_string(&f).ok().as_deref() != Some(&t) {
                let _ = std::fs::create_dir_all(f.parent().unwrap());
                std::fs::write(f, t).map_err(|e| e.to_string())?;
            }
        }
        Ok(s)
    }
    fn run(&self, args: &[&str], env: &[(&str, &str)], input: &[u8], bare: bool) -> Result<Vec<u8>, String> {
        let mut c = Command::new(&self.git);
        for o in ["core.quotepath=off", "core.autocrlf=false", "core.safecrlf=false", "core.longpaths=true", "core.fsmonitor=false", "core.untrackedCache=false", "core.compression=1", "gc.auto=0", "core.excludesFile=", "core.hooksPath="] {
            c.arg("-c").arg(o);
        }
        c.args(args).current_dir(if bare { &self.dir } else { &self.work }).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c.env_clear().envs(self.env.iter().map(|(k, v)| (k, v)));
        for (k, v) in [("GIT_CONFIG_NOSYSTEM", "1"), ("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" }), ("GIT_LITERAL_PATHSPECS", "1"), ("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0")] {
            c.env(k, v);
        }
        if !bare {
            c.env("GIT_DIR", &self.dir).env("GIT_WORK_TREE", &self.work);
        }
        c.envs(env.iter().copied());
        hidden(&mut c);
        let mut p = c.spawn().map_err(|e| format!("git did not start: {}", e))?;
        let (mut i, mut o, mut e) = (p.stdin.take().unwrap(), p.stdout.take().unwrap(), p.stderr.take().unwrap());
        std::thread::scope(|s| {
            s.spawn(move || {
                let _ = i.write_all(input);
            });
            let out = s.spawn(move || {
                let mut b = vec![];
                let _ = o.read_to_end(&mut b);
                b
            });
            let err = s.spawn(move || {
                let mut b = vec![];
                let _ = e.read_to_end(&mut b);
                b
            });
            let end = Instant::now() + WAIT;
            let st = loop {
                match p.try_wait() {
                    Ok(Some(st)) => break Ok(st),
                    Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(4)),
                    Ok(None) => {
                        kill_tree(p.id());
                        let _ = p.wait();
                        break Err("It took too long.".to_string());
                    }
                    Err(e) => break Err(e.to_string()),
                }
            };
            let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
            if st?.success() { Ok(out) } else { Err(String::from_utf8_lossy(&err).trim().chars().take(400).collect()) }
        })
    }
    fn text(&self, args: &[&str]) -> Result<String, String> {
        Ok(String::from_utf8_lossy(&self.run(args, &[], b"", false)?).trim().to_string())
    }
    fn straight(&self, rel: &str, known: &mut HashMap<PathBuf, bool>) -> bool {
        straight(&self.work, rel, known)
    }
    /// may this file be written? Not when a link stands on its way (git would write through a junction of Windows, into somebody else's
    /// folder), and not when a folder stands in its place (git would delete that with all that is in it)
    fn free(&self, rel: &str, known: &mut HashMap<PathBuf, bool>) -> bool {
        let is = |p: &Path, ok: fn(&std::fs::Metadata) -> bool| match std::fs::symlink_metadata(p) {
            Ok(m) => ok(&m),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
        let mut at = self.work.clone();
        for c in Path::new(rel).parent().into_iter().flat_map(Path::components) {
            let std::path::Component::Normal(n) = c else { return false };
            at.push(n);
            if !*known.entry(at.clone()).or_insert_with(|| is(&at, std::fs::Metadata::is_dir)) {
                return false;
            }
        }
        is(&self.work.join(rel), std::fs::Metadata::is_file)
    }
    /// the folder as it is now
    fn take(&self) -> Result<String, String> {
        let out = self.run(&["ls-files", "-z", "-o", "-m", "-d", "--exclude-standard"], &[], b"", false)?;
        let first = !self.dir.join("index").is_file();
        let (mut add, mut gone, mut known, mut bytes, mut seen) = (vec![], vec![], HashMap::new(), 0u64, HashSet::new());
        for rel in out.split(|b| *b == 0).filter(|b| !b.is_empty()) {
            // (a name that is no text, and another repository inside: "sub/")
            let Ok(rel) = std::str::from_utf8(rel) else { continue };
            if rel.ends_with('/') || !seen.insert(rel) {
                continue;
            }
            match std::fs::symlink_metadata(self.work.join(rel)) {
                Ok(m) if m.is_file() && m.len() <= ONE && self.straight(rel, &mut known) => {
                    bytes += m.len();
                    add.push(rel);
                }
                _ => gone.push(rel),
            }
        }
        if add.len() > FILES || bytes > BYTES {
            return Err(LARGE.into());
        }
        let list = |l: &[&str]| l.iter().flat_map(|r| r.bytes().chain([0])).collect::<Vec<u8>>();
        if !gone.is_empty() {
            self.run(&["update-index", "-z", "--force-remove", "--stdin"], &[], &list(&gone), false)?;
        }
        if !add.is_empty() && self.run(&["update-index", "-z", "--add", "--stdin"], &[], &list(&add), false).is_err() {
            // one that cannot be read (another program holds it) must not cost the others
            add.retain(|r| std::fs::File::open(self.work.join(r)).is_ok_and(|mut f| f.read(&mut [0; 1]).is_ok()));
            self.run(&["update-index", "-z", "--add", "--stdin"], &[], &list(&add), false)?;
        }
        if first && add.is_empty() && !self.dir.join("index").is_file() {
            // an empty folder has an empty state
            self.run(&["read-tree", "--empty"], &[], b"", false)?;
        }
        self.text(&["write-tree"])
    }
    fn hold(&self, tree: &str) -> Result<(), String> {
        self.run(&["update-ref", &format!("refs/points/{}", tree), tree], &[], b"", false).map(|_| ())
    }
    /// every file that a state holds
    fn files(&self, tree: &str) -> Result<HashSet<String>, String> {
        let out = self.run(&["ls-tree", "-r", "-z", "--name-only", tree], &[], b"", false)?;
        Ok(out.split(|b| *b == 0).filter(|b| !b.is_empty()).map(|b| spelled(&String::from_utf8_lossy(b))).collect())
    }
    /// what differs between two states: (path, "created" | "changed" | "deleted")
    fn between(&self, a: &str, b: &str) -> Result<Vec<(String, &'static str)>, String> {
        if a == b {
            return Ok(vec![]);
        }
        let out = self.run(&["diff-tree", "-r", "-z", "--no-renames", "--name-status", a, b], &[], b"", false)?;
        let t = String::from_utf8_lossy(&out).into_owned();
        let l: Vec<&str> = t.split('\0').collect();
        Ok(l.chunks_exact(2).map(|p| (p[1].to_string(), match p[0] { "A" => "created", "D" => "deleted", _ => "changed" })).collect())
    }
    /// the folder is put back from `now` to `want` (of some files alone: `only`); what could not be is named
    fn back(&self, now: &str, want: &str, only: Option<&HashSet<String>>) -> Result<Vec<String>, String> {
        let mine = |l: Vec<(String, &'static str)>| l.into_iter().filter(|x| only.is_none_or(|o| o.contains(&x.0))).collect::<Vec<_>>();
        let l = mine(self.between(now, want)?);
        let ix = self.dir.join(format!("back-{}", rand_hex(5))).to_string_lossy().into_owned();
        let env = [("GIT_INDEX_FILE", ix.as_str())];
        let r = self.run(&["read-tree", want], &env, b"", false);
        let mut known = HashMap::new();
        for (p, _) in l.iter().filter(|x| x.1 == "deleted") {
            let f = self.work.join(p);
            if self.straight(p, &mut known) && std::fs::remove_file(&f).is_ok() {
                // (and the folders that stood only for it)
                let mut up = f.parent();
                while let Some(d) = up.filter(|d| *d != self.work && std::fs::remove_dir(d).is_ok()) {
                    up = d.parent();
                }
            }
        }
        let mut known = HashMap::new();
        let put: Vec<u8> = l.iter().filter(|x| x.1 != "deleted" && self.free(&x.0, &mut known)).flat_map(|x| x.0.bytes().chain([0])).collect();
        // (one that is held open by another program does not stop the others: what did not work is seen below)
        let r = r.map(|_| if put.is_empty() { None } else { self.run(&["checkout-index", "-f", "-z", "--stdin"], &env, &put, false).err() });
        let _ = std::fs::remove_file(&ix);
        r?;
        let is = self.take()?;
        Ok(mine(self.between(&is, want)?).into_iter().map(|x| x.0).collect())
    }
    fn diff(&self, a: &str, b: &str) -> Result<String, String> {
        let out = self.run(&["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "-U3", a, b], &[], b"", false)?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}
pub const LARGE: &str = "This folder is too large to go back in.";

// ------------------------------------------------------------------------------------------------ the points of a chat

/// state\points\chats\<chat>.json: { folder, list: [{at, tree, end}], undo: {..} }
/// a name in the folder, so that two spellings of one file are one
fn spelled(rel: &str) -> String {
    let t = rel.replace('\\', "/");
    if cfg!(windows) { t.to_lowercase() } else { t }
}
fn book(cfg: &Config, sid: &str) -> PathBuf {
    let clean: String = sid.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    cfg.state_dir.join("points").join("chats").join(format!("{}.json", clean))
}
fn read(cfg: &Config, sid: &str) -> Value {
    read_json(&book(cfg, sid)).filter(Value::is_object).unwrap_or_else(|| json!({"list": []}))
}
fn change(cfg: &Config, sid: &str, f: impl FnOnce(&mut Value)) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = read(cfg, sid);
    f(&mut v);
    let p = book(cfg, sid);
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let _ = write_json(&p, &v);
}
/// the point that stands before the message of this time: the newest one that is older, when no other message lies between them
fn point_of<'a>(book: &'a Value, asked: &[u64], at: u64) -> Option<&'a Value> {
    let before = asked.iter().copied().filter(|t| *t < at).max().unwrap_or(0);
    book["list"].as_array()?.iter().rev().find(|p| p["at"].as_u64().is_some_and(|t| t <= at && t >= before))
}
/// the lines of a chat's file up to its message of this time, for whoever goes on from there: a maker's own program knows the chat
/// as it was, so it begins anew and is told what was said (chats.rs, hand_over)
pub(crate) fn told_anew(lines: Vec<Value>) -> Vec<Value> {
    lines
        .into_iter()
        .filter(|o| !matches!(str_of(o, "type"), "claude_started" | "codex_thread" | "devin_thread" | "made_room"))
        .map(|mut o| {
            if o["type"] == json!("session") {
                if let Some(s) = o.as_object_mut() {
                    s.remove("claudeSession");
                }
            }
            if let Some(m) = o["message"].as_object_mut().filter(|m| m.get("role") == Some(&json!("assistant"))) {
                m.remove("claudeOk");
                m.remove("geminiOk");
                m.insert("anew".into(), json!(true));
            }
            o
        })
        .collect()
}
/// what the owner said about lines of a change, as one message: (file, line, what stands there, words)
pub(crate) fn comments(l: &[(String, u32, String, String)]) -> String {
    let mut o = vec![if l.len() == 1 { "About what you changed:".to_string() } else { "About what you changed, line by line:".to_string() }];
    o.extend(l.iter().map(|(path, no, code, words)| format!("- {}, line {} (`{}`): {}", path, no, code.trim().chars().take(120).collect::<String>().replace('`', "'"), words.trim())));
    o.join("\n")
}
/// the first words of what stands in front of a message after something went back, or after the chat moved to another folder (place.rs)
const NOTES: [&str; 3] = ["(Vabrik: this chat is now the one of a project's architect: ", "(Vabrik: the owner has ", "(Vabrik: from now on this chat works in another folder: "];
/// a message without it
pub(crate) fn said(text: &str) -> &str {
    if !NOTES.iter().any(|n| text.starts_with(n)) {
        return text;
    }
    text.split_once(")\n\n").map_or(text, |x| x.1)
}
/// all of a file or nothing of it
pub(crate) fn whole(p: &Path, b: &[u8]) -> std::io::Result<()> {
    let n = p.with_extension(format!("{}.new", rand_hex(4)));
    std::fs::write(&n, b)?;
    std::fs::rename(&n, p).inspect_err(|_| {
        let _ = std::fs::remove_file(&n);
    })
}
/// the chat works elsewhere from now on: what was kept is of the other folder
pub(crate) fn forget_folder(cfg: &Config, sid: &str) {
    change(cfg, sid, |b| {
        (b["list"], b["undo"]) = (json!([]), Value::Null);
        b["why"] = json!("The chat worked in another folder then.");
    });
}
/// the place of the owner's message of this time in a chat's lines
fn place(lines: &[Value], at: u64) -> Option<usize> {
    lines.iter().position(|o| o["type"] == json!("message") && o["message"]["role"] == json!("user") && o["message"]["timestamp"].as_u64() == Some(at))
}
/// the same message, when only the time of the state kept before it is known: what a line under an answer goes by
fn place_or_point(lines: &[Value], at: u64) -> Option<(usize, u64)> {
    let first = || {
        let t = asked(lines).into_iter().filter(|t| *t >= at).min()?;
        Some((place(lines, t)?, t))
    };
    place(lines, at).map(|i| (i, at)).or_else(first)
}
/// where the message is that somebody wants to go back to before
fn message(book: &Value, lines: &[Value], at: u64) -> Result<(usize, u64), String> {
    let kept = book["list"].as_array().is_some_and(|l| l.iter().any(|p| p["at"] == json!(at)));
    let i = if kept { place_or_point(lines, at) } else { place(lines, at).map(|i| (i, at)) };
    i.ok_or_else(|| "That message is not in the chat any more.".into())
}
fn asked(lines: &[Value]) -> Vec<u64> {
    lines.iter().filter(|o| o["type"] == json!("message") && o["message"]["role"] == json!("user")).filter_map(|o| o["message"]["timestamp"].as_u64()).collect()
}

impl Shared {
    /// the folder of a chat whose model may change files there
    fn point_folder(&self, sid: &str) -> Option<PathBuf> {
        let mut c = self.lock();
        let l = c.live_by_sid(sid)?;
        (matches!(l.kind, LiveKind::Plain | LiveKind::Orch { .. }) && l.remote.is_none()).then(|| PathBuf::from(&l.cwd))
    }
    /// the files under these places that were there before this message and that going back would not bring back: too large, left out by
    /// the folder's .gitignore, or no point was taken. `git`: git deletes, which leaves alone what .gitignore names. What programs make again is not counted, and nothing the answer made itself
    pub(crate) fn not_kept(&self, sid: &str, folder: &Path, to: &[PathBuf], git: bool) -> Vec<String> {
        const MANY: usize = 20_000;
        let b = read(&self.cfg, sid);
        // (the point of this message has no end yet)
        let now = b["list"].as_array().and_then(|l| l.last()).filter(|p| p["end"].is_null() && same_path(Path::new(str_of(&b, "folder")), folder));
        let since = now.and_then(|p| p["at"].as_u64()).unwrap_or(u64::MAX);
        let held = now.and_then(|p| Store::of(&self.cfg, folder).and_then(|s| s.files(str_of(p, "tree"))).ok()).unwrap_or_default();
        let own = normalize(folder);
        let (mut l, mut todo, mut seen) = (vec![], to.to_vec(), 0usize);
        while let Some(f) = todo.pop() {
            seen += 1;
            if seen > MANY || l.len() > 200 {
                l.push("more files than can be looked at".into());
                break;
            }
            let Ok(m) = std::fs::symlink_metadata(&f) else { continue };
            let name = f.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let rel = normalize(&f).strip_prefix(&own).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| f.to_string_lossy().into_owned());
            if m.is_dir() {
                if name == ".git" && f.parent().is_some_and(|p| same_path(p, &own)) && !to.contains(&f) {
                    // (a pattern does not take it, nor does git itself)
                    continue;
                }
                if !crate::freecmd::made_again(&name) {
                    todo.extend(std::fs::read_dir(&f).into_iter().flatten().flatten().map(|e| e.path()));
                }
                continue;
            }
            let born = m.created().or_else(|_| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
            // (a point that holds something leaves a small file out only for .gitignore's sake)
            let not_gits = git && !held.is_empty() && m.len() <= ONE;
            if born < since && !not_gits && !held.contains(&spelled(&rel)) && !crate::freecmd::left_over(&name) {
                l.push(rel);
            }
        }
        l.sort();
        l
    }
    /// before a message goes out. It costs a moment; a folder that takes longer has no point this time, and is ready the next
    pub(crate) fn point_before(self: &Arc<Self>, sid: &str) {
        let Some(folder) = self.point_folder(sid) else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        let (me, id, at) = (self.clone(), sid.to_string(), now_ms());
        std::thread::spawn(move || {
            let r = Store::of(&me.cfg, &folder).and_then(|s| {
                let turn = turn_of(&s.dir);
                let _g = turn.lock().unwrap_or_else(|e| e.into_inner());
                let t = s.take()?;
                s.hold(&t)?;
                Ok(t)
            });
            // (too late: the model may have changed something by now)
            if tx.send(()).is_err() {
                return;
            }
            let made = r.is_ok();
            change(&me.cfg, &id, |b| {
                b["folder"] = json!(folder.to_string_lossy());
                b["why"] = r.as_ref().err().map_or(Value::Null, |e| json!(e));
                if let (Ok(t), Some(l)) = (r, b["list"].as_array_mut()) {
                    // (the next message went out before anybody looked: the answer before it ended here)
                    if let Some(p) = l.last_mut().filter(|p| p["end"].is_null()) {
                        p["end"] = json!(t);
                    }
                    l.push(json!({"at": at, "tree": t}));
                    let old = now_ms().saturating_sub(DAYS * 86_400_000);
                    l.retain(|p| p["at"].as_u64().unwrap_or(0) > old);
                    let n = l.len().saturating_sub(KEEP);
                    l.drain(..n);
                }
            });
            if made {
                me.emit(json!({"t": "changed", "sid": id, "at": at}));
            }
        });
        let _ = rx.recv_timeout(Duration::from_millis(4000));
    }
    /// a turn is over: which point it began with is read now, and the rest on a thread, because the next message may go out at once
    pub(crate) fn point_over(self: &Arc<Self>, lid: u64, aborted: bool) {
        let Some((sid, well)) = self.lock().lives.get(&lid).filter(|l| !l.kind.is_worker()).and_then(|l| Some((l.id.clone()?, l.error.is_none() && !aborted))) else { return };
        let at = read(&self.cfg, &sid)["list"].as_array().and_then(|l| l.last()).filter(|p| p["end"].is_null()).and_then(|p| p["at"].as_u64());
        // (the owner's hooks for this moment, after it is known which files changed)
        let hooks = self.hooks_hold(&sid);
        if at.is_none() && !hooks {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let n = at.and_then(|at| me.point_after(&sid, at));
            if let (Some((files, plus, minus)), Some(at)) = (n, at) {
                me.emit(json!({"t": "changed", "sid": sid, "at": at, "files": files, "plus": plus, "minus": minus, "open": me.point_open(&sid, at), "plain": me.nocode_of(&sid)}));
            }
            if hooks {
                me.hooks_turn(&sid, at.filter(|_| n.is_some()), well);
                me.hooks_free(&sid);
            }
        });
    }
    /// the messages one can go back to, newest first: {at, text, files}
    pub(crate) fn point_list(&self, sid: &str) -> Result<Vec<Value>, String> {
        let (_, l) = self.chat_lines(sid)?;
        let (b, asked) = (read(&self.cfg, sid), asked(&l));
        Ok(l.iter()
            .rev()
            .filter(|o| o["type"] == json!("message") && o["message"]["role"] == json!("user"))
            .filter_map(|o| {
                let at = o["message"]["timestamp"].as_u64()?;
                Some(json!({"at": at, "text": crate::shorts::bare(&text_of(&o["message"]["content"])).0, "files": point_of(&b, &asked, at).map(|p| p["n"][0].clone())}))
            })
            .collect())
    }
    /// it went back, and nothing new was said yet
    pub(crate) fn point_can_undo(&self, sid: &str) -> bool {
        read(&self.cfg, sid)["undo"].is_object()
    }
    /// the points of a chat, and what the answers after them changed: [{at, files?, plus, minus}]
    pub(crate) fn point_marks(&self, sid: &str) -> Value {
        let plain = self.nocode_of(sid);
        json!(read(&self.cfg, sid)["list"].as_array().into_iter().flatten().map(|p| json!({"plain": plain, "at": p["at"], "files": p["n"][0], "plus": p["n"][1], "minus": p["n"][2], "open": p["open"]})).collect::<Vec<_>>())
    }
    /// the folder changed once more after an answer, and by its work (a team's finished piece came in): it counts as this answer's too
    pub(crate) fn point_again(self: &Arc<Self>, sid: &str, at: u64) {
        change(&self.cfg, sid, |b| {
            if let Some(p) = b["list"].as_array_mut().and_then(|l| l.last_mut()).filter(|p| p["at"] == json!(at)) {
                p["end"] = Value::Null;
            }
        });
        if let Some((files, plus, minus)) = self.point_after(sid, at) {
            self.emit(json!({"t": "changed", "sid": sid, "at": at, "files": files, "plus": plus, "minus": minus, "open": self.point_open(sid, at), "plain": self.nocode_of(sid)}));
        }
    }
    /// what of it a person wants to look at (nocode.rs)
    pub(crate) fn point_open(&self, sid: &str, at: u64) -> Value {
        read(&self.cfg, sid)["list"].as_array().and_then(|l| l.iter().find(|p| p["at"] == json!(at)).map(|p| p["open"].clone())).unwrap_or_default()
    }
    /// an answer is done: what it changed, for the line under it. (files, lines added, lines taken away)
    pub(crate) fn point_after(self: &Arc<Self>, sid: &str, at: u64) -> Option<(usize, usize, usize)> {
        let b = read(&self.cfg, sid);
        let p = b["list"].as_array()?.iter().find(|p| p["at"] == json!(at) && p["end"].is_null())?.clone();
        let s = Store::of(&self.cfg, Path::new(str_of(&b, "folder"))).ok()?;
        let turn = turn_of(&s.dir);
        let _g = turn.lock().unwrap_or_else(|e| e.into_inner());
        let end = s.take().ok()?;
        s.hold(&end).ok()?;
        change(&self.cfg, sid, |b| {
            if let Some(l) = b["list"].as_array_mut().and_then(|l| l.iter_mut().find(|x| x["at"] == p["at"])) {
                l["end"] = json!(end);
            }
        });
        let l = s.between(str_of(&p, "tree"), &end).ok()?;
        let n = l.len();
        if n == 0 {
            return None;
        }
        let open = crate::nocode::to_open(Path::new(str_of(&b, "folder")), &l.into_iter().map(|x| x.0).collect::<Vec<_>>());
        let d = crate::phonework::by_file(&s.diff(str_of(&p, "tree"), &end).unwrap_or_default());
        let (plus, minus) = (d.iter().map(|f| f.plus).sum::<usize>(), d.iter().map(|f| f.minus).sum::<usize>());
        change(&self.cfg, sid, |b| {
            if let Some(l) = b["list"].as_array_mut().and_then(|l| l.iter_mut().find(|x| x["at"] == p["at"])) {
                l["n"] = json!([n, plus, minus]);
                l["open"] = json!(open);
            }
        });
        Some((n, plus, minus))
    }
    fn chat_lines(&self, sid: &str) -> Result<(PathBuf, Vec<Value>), String> {
        let row = self.chat_row(sid).filter(|r| r["research"] != json!(true)).ok_or("That chat is not there any more.")?;
        let f = PathBuf::from(str_of(&row, "file"));
        let l = crate::chats::lines(&f);
        Ok((f, l))
    }
    /// what an answer changed (`at`: the message it answers), or all since the oldest point of the chat: file by file
    pub fn point_changes(&self, sid: &str, at: Option<u64>) -> Result<Value, String> {
        let (_, l) = self.chat_lines(sid)?;
        let b = read(&self.cfg, sid);
        let p = match at {
            Some(t) => point_of(&b, &asked(&l), t),
            None => b["list"].as_array().and_then(|l| l.first()),
        };
        let none = || b["why"].as_str().unwrap_or("Nothing was kept of the files at that time.").to_string();
        let p = p.ok_or_else(none)?;
        let s = Store::of(&self.cfg, Path::new(str_of(&b, "folder")))?;
        let turn = turn_of(&s.dir);
        let _g = turn.lock().unwrap_or_else(|e| e.into_inner());
        let to = match p["end"].as_str().filter(|_| at.is_some()) {
            Some(e) => e.to_string(),
            None => s.take()?,
        };
        let all = s.between(str_of(p, "tree"), &to)?;
        let mut left = SHOWN;
        let diffs = crate::phonework::by_file(&s.diff(str_of(p, "tree"), &to)?);
        let files: Vec<Value> = all
            .iter()
            .map(|(path, how)| {
                let d = diffs.iter().find(|d| d.path == *path);
                let mut v = json!({"path": path, "how": how, "plus": d.map_or(0, |d| d.plus), "minus": d.map_or(0, |d| d.minus)});
                if let Some(d) = d {
                    // (a very long one is told and not shown)
                    if d.text.len() <= left.min(SHOWN / 4) {
                        left -= d.text.len();
                        v["diff"] = json!(d.text);
                    } else {
                        v["long"] = json!(true);
                    }
                }
                v
            })
            .collect();
        Ok(json!({"sid": sid, "at": at, "folder": b["folder"], "files": files}))
    }
    /// what going back to before a message would do
    pub fn point_look(&self, sid: &str, at: u64) -> Result<Value, String> {
        let (_, l) = self.chat_lines(sid)?;
        let b = read(&self.cfg, sid);
        let (i, at) = message(&b, &l, at)?;
        let after = l[i + 1..].iter().filter(|o| o["type"] == json!("message") && matches!(str_of(&o["message"], "role"), "user" | "assistant")).count();
        let mut v = json!({"sid": sid, "at": at, "text": crate::shorts::bare(&text_of(&l[i]["message"]["content"])).0, "after": after, "files": []});
        let Some(p) = point_of(&b, &asked(&l), at) else {
            v["why"] = json!(b["why"].as_str().unwrap_or("Nothing was kept of the files at that time."));
            return Ok(v);
        };
        let r = Store::of(&self.cfg, Path::new(str_of(&b, "folder"))).and_then(|s| {
            let turn = turn_of(&s.dir);
            let _g = turn.lock().unwrap_or_else(|e| e.into_inner());
            let now = s.take()?;
            let last = b["list"].as_array().and_then(|l| l.last()).and_then(|p| p["end"].as_str()).map(String::from);
            // what changed after this chat's last answer was somebody else: the owner, a program, another chat
            let other: HashSet<String> = last.map(|e| s.between(&e, &now)).transpose()?.unwrap_or_default().into_iter().map(|x| x.0).collect();
            Ok(s.between(str_of(p, "tree"), &now)?
                .into_iter()
                .map(|(path, how)| json!({"path": path, "does": match how { "created" => "goes", "deleted" => "returns", _ => "back" }, "other": other.contains(&path)}))
                .collect::<Vec<_>>())
        });
        match r {
            Ok(f) => v["files"] = json!(f),
            Err(e) => v["why"] = json!(e),
        }
        Ok(v)
    }
    /// back to before a message: the chat, the files, or both. Gives the words of that message back, for the box
    pub fn point_back(self: &Arc<Self>, sid: &str, at: u64, chat: bool, files: bool) -> Result<Value, String> {
        if !chat && !files {
            return Err("Choose what goes back.".into());
        }
        let busy = |c: &mut crate::core::Core| c.live_by_sid(sid).is_some_and(|l| l.streaming) || c.index["chats"][sid]["waiting"].is_object();
        if busy(&mut self.lock()) {
            return Err("It is still at work. Stop it first.".into());
        }
        let (file, l) = self.chat_lines(sid)?;
        let (i, at) = message(&read(&self.cfg, sid), &l, at)?;
        let words = text_of(&l[i]["message"]["content"]);
        let (words, along) = crate::shorts::bare(&words);
        let along = self.short_ids(words, along);
        let b = read(&self.cfg, sid);
        let mut undo = json!({"at": at, "made": now_ms()});
        let mut left = vec![];
        if files {
            let p = point_of(&b, &asked(&l), at).ok_or_else(|| b["why"].as_str().unwrap_or("Nothing was kept of the files at that time.").to_string())?;
            let s = Store::of(&self.cfg, Path::new(str_of(&b, "folder")))?;
            let turn = turn_of(&s.dir);
            let _g = turn.lock().unwrap_or_else(|e| e.into_inner());
            let now = s.take()?;
            s.hold(&now)?;
            let want = str_of(p, "tree");
            undo["tree"] = json!(now);
            undo["files"] = json!(s.between(&now, want)?.into_iter().map(|x| x.0).collect::<Vec<_>>());
            left = s.back(&now, want, None)?;
        }
        if chat {
            // the program behind the chat has it in its memory: it goes, and the next message starts another
            {
                let mut c = self.lock();
                if let Some(lid) = c.by_sid.get(sid).copied() {
                    crate::core::close_live(&mut c, lid);
                }
            }
            let copy = self.cfg.state_dir.join("points").join("cut").join(format!("{}.jsonl", rand_hex(8)));
            std::fs::create_dir_all(copy.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::copy(&file, &copy).map_err(|e| format!("The chat could not be kept: {}", e))?;
            let t: String = told_anew(l[..i].to_vec()).iter().map(|o| format!("{}\n", o)).collect();
            whole(&file, t.as_bytes()).map_err(|e| format!("The chat could not be changed: {}", e))?;
            undo["cut"] = json!(copy.to_string_lossy());
            undo["len"] = json!(t.len());
            undo["asides"] = json!(self.asides_take(sid, at));
        }
        let note = match (chat, files) {
            (true, true) => Value::Null,
            (false, _) => json!(format!("(Vabrik: the owner has put the files of this folder back to how they were before the message \"{}\". What was changed since is gone from them. Look at a file before you rely on it.)", one_line(&words, 120))),
            (true, false) => json!("(Vabrik: the owner has taken back the end of this chat, but not the files. They may hold work that is not in the chat any more. Look at a file before you rely on it.)"),
        };
        self.chat_put(sid, |r| r["note"] = note);
        if let Some(old) = read(&self.cfg, sid)["undo"]["cut"].as_str() {
            let _ = std::fs::remove_file(old);
        }
        change(&self.cfg, sid, |b| b["undo"] = undo);
        self.push_sessions();
        self.emit(json!({"t": "rewound", "sid": sid, "at": at, "chat": chat, "files": files}));
        Ok(json!({"ok": true, "text": if chat { words } else { "" }, "along": if chat { along } else { vec![] }, "left": left, "undo": true}))
    }
    /// the owner's last message, to say it anew: its words, the files that went along, and what going back would do
    pub fn point_last(&self, sid: &str) -> Result<Value, String> {
        let l = self.point_list(sid)?;
        let at = l.first().and_then(|m| m["at"].as_u64()).ok_or("There is no message in this chat yet.")?;
        let (_, all) = self.chat_lines(sid)?;
        let whole = place(&all, at).map(|i| text_of(&all[i]["message"]["content"])).unwrap_or_default();
        let (words, ids) = crate::shorts::bare(&whole);
        let mut v = self.point_look(sid, at)?;
        v["along"] = json!(self.short_ids(words, ids));
        Ok(v)
    }
    /// ... and forward again, as long as nothing new was said
    pub fn point_undo(self: &Arc<Self>, sid: &str) -> Result<Value, String> {
        let b = read(&self.cfg, sid);
        let u = b["undo"].clone();
        if !u.is_object() {
            return Err("There is nothing to undo.".into());
        }
        let (file, _) = self.chat_lines(sid)?;
        if let Some(cut) = u["cut"].as_str() {
            if std::fs::metadata(&file).map(|m| m.len()).ok() != u["len"].as_u64() {
                return Err("The chat has gone on since then.".into());
            }
            let t = std::fs::read(cut).map_err(|e| format!("What was taken back is not there any more: {}", e))?;
            {
                let mut c = self.lock();
                if let Some(lid) = c.by_sid.get(sid).copied() {
                    crate::core::close_live(&mut c, lid);
                }
            }
            whole(&file, &t).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(cut);
            self.asides_return(sid, &u["asides"]);
        }
        let mut left = vec![];
        if let Some(t) = u["tree"].as_str() {
            let s = Store::of(&self.cfg, Path::new(str_of(&b, "folder")))?;
            let turn = turn_of(&s.dir);
            let _g = turn.lock().unwrap_or_else(|e| e.into_inner());
            let only: HashSet<String> = u["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(String::from)).collect();
            left = s.back(&s.take()?, t, Some(&only))?;
        }
        change(&self.cfg, sid, |b| b["undo"] = Value::Null);
        self.chat_put(sid, |r| r["note"] = Value::Null);
        self.push_sessions();
        self.emit(json!({"t": "rewound", "sid": sid, "undo": true}));
        Ok(json!({"ok": true, "left": left}))
    }
    /// a message goes out: from now on there is no way forward again
    pub(crate) fn point_settled(&self, sid: &str) {
        if let Some(cut) = read(&self.cfg, sid)["undo"].as_object().map(|u| u.get("cut").and_then(|c| c.as_str()).map(String::from)) {
            if let Some(f) = cut {
                let _ = std::fs::remove_file(f);
            }
            change(&self.cfg, sid, |b| b["undo"] = Value::Null);
        }
    }
    /// a chat is deleted: its points go with it, and once in a while what nothing points to any more
    pub(crate) fn points_drop(&self, sid: &str) {
        let b = read(&self.cfg, sid);
        if let Some(f) = b["undo"]["cut"].as_str() {
            let _ = std::fs::remove_file(f);
        }
        let _ = std::fs::remove_file(book(&self.cfg, sid));
    }
}
/// what no chat needs any more is let go of: at the program's start, on a thread of its own
pub(crate) fn tidy(cfg: &Config) {
    let root = cfg.state_dir.join("points");
    let mut need: HashMap<String, HashSet<String>> = HashMap::new();
    for f in std::fs::read_dir(root.join("chats")).into_iter().flatten().flatten() {
        let Some(mut b) = read_json(&f.path()) else { continue };
        let old = now_ms().saturating_sub(DAYS * 86_400_000);
        if let Some(l) = b["list"].as_array_mut() {
            l.retain(|p| p["at"].as_u64().unwrap_or(0) > old);
            if l.is_empty() {
                let _ = std::fs::remove_file(f.path());
                continue;
            }
        }
        let n = need.entry(name_of(Path::new(str_of(&b, "folder")))).or_default();
        for p in b["list"].as_array().into_iter().flatten() {
            n.extend([&p["tree"], &p["end"]].into_iter().filter_map(|t| t.as_str().map(String::from)));
        }
        n.extend(b["undo"]["tree"].as_str().map(String::from));
    }
    for d in std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()).filter(|d| d.join("HEAD").is_file()) {
        let id = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let turn = turn_of(&d);
        let _g = turn.lock().unwrap_or_else(|e| e.into_inner());
        let Some(keep) = need.get(&id) else {
            let _ = std::fs::remove_dir_all(&d);
            continue;
        };
        let s = Store { dir: d.clone(), work: d.clone(), git: PathBuf::from(&cfg.git), env: clean_env(cfg), skip: vec![] };
        let refs = d.join("refs").join("points");
        let gone: Vec<PathBuf> = std::fs::read_dir(&refs).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !keep.contains(&*p.file_name().unwrap_or_default().to_string_lossy())).collect();
        for g in &gone {
            let _ = std::fs::remove_file(g);
        }
        if !gone.is_empty() {
            let _ = s.run(&["-c", "pack.compression=1", "gc", "-q", "--prune=now"], &[], b"", true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(d: &Path) -> Config {
        let s = d.join("state").to_string_lossy().into_owned();
        Config::load(&|k| (k == "QD_STATE").then(|| s.clone()).or_else(|| std::env::var(k).ok()))
    }
    fn put(d: &Path, f: &str, t: &str) {
        let p = d.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap();
    }
    fn all(d: &Path) -> std::collections::BTreeMap<String, String> {
        let (mut o, mut l) = (std::collections::BTreeMap::new(), vec![d.to_path_buf()]);
        while let Some(x) = l.pop() {
            for e in std::fs::read_dir(x).unwrap().flatten() {
                if e.path().is_dir() { l.push(e.path()) } else { o.insert(e.path().strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/"), String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned()); }
            }
        }
        o
    }

    #[test]
    fn a_folder_goes_back_byte_for_byte_and_forward_again() {
        let d = std::env::temp_dir().join(format!("vabrik-points-{}", rand_hex(4)));
        let f = d.join("work");
        let cfg = cfg(&d);
        put(&f, "a.txt", "one\r\ntwo\n");
        put(&f, "src/b.rs", "fn b() {}\n");
        put(&f, "src/deep/c with a space & \u{e4}.txt", "c");
        put(&f, ".gitattributes", "* text=auto eol=lf\n");
        put(&f, "node_modules/x/i.js", "not kept");
        put(&f, "gone.txt", "will be deleted");
        std::fs::write(f.join("large.bin"), vec![7u8; ONE as usize + 1]).unwrap();
        let s = Store::of(&cfg, &f).unwrap();
        let t0 = s.take().unwrap();
        s.hold(&t0).unwrap();
        let was = all(&f);
        assert_eq!(s.take().unwrap(), t0);
        // what a model does meanwhile
        put(&f, "a.txt", "one\r\nTWO\n");
        put(&f, "new/dir/n.txt", "new");
        std::fs::remove_file(f.join("gone.txt")).unwrap();
        put(&f, "node_modules/x/i.js", "changed, and not ours");
        let t1 = s.take().unwrap();
        s.hold(&t1).unwrap();
        let mut ch = s.between(&t0, &t1).unwrap();
        ch.sort();
        assert_eq!(ch, [("a.txt".to_string(), "changed"), ("gone.txt".into(), "deleted"), ("new/dir/n.txt".into(), "created")]);
        assert!(s.diff(&t0, &t1).unwrap().contains("+TWO"));
        let now = all(&f);
        assert_eq!(s.back(&t1, &t0, None).unwrap(), Vec::<String>::new());
        let mut back = all(&f);
        assert_eq!(back.insert("node_modules/x/i.js".into(), "not kept".into()).as_deref(), Some("changed, and not ours"));
        assert_eq!(back, was);
        assert!(!f.join("new").exists());
        // and forward: only one file of it, then all
        assert_eq!(s.back(&t0, &t1, Some(&["a.txt".to_string()].into())).unwrap(), Vec::<String>::new());
        assert!(f.join("gone.txt").exists() && std::fs::read_to_string(f.join("a.txt")).unwrap().contains("TWO"));
        let is = s.take().unwrap();
        assert_eq!(s.back(&is, &t1, None).unwrap(), Vec::<String>::new());
        assert_eq!(all(&f), now);
        // no trace in the folder, and nothing of a folder that is a repository is touched
        assert!(!f.join(".git").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_link_leads_nowhere() {
        let d = std::env::temp_dir().join(format!("vabrik-points-{}", rand_hex(4)));
        let (f, out) = (d.join("work"), d.join("elsewhere"));
        put(&f, "sub/a.txt", "a");
        put(&out, "a.txt", "somebody else's");
        let s = Store::of(&cfg(&d), &f).unwrap();
        let t0 = s.take().unwrap();
        std::fs::remove_dir_all(f.join("sub")).unwrap();
        if link(&out, &f.join("sub")) {
            let t1 = s.take().unwrap();
            let left = s.back(&t1, &t0, None).unwrap_or_default();
            assert_eq!(std::fs::read_to_string(out.join("a.txt")).unwrap(), "somebody else's");
            assert_eq!(left, ["sub/a.txt"]);
        }
        // a folder stands where the file was, and holds something that no point has: it stays
        put(&f, "b", "b");
        let t2 = s.take().unwrap();
        std::fs::remove_file(f.join("b")).unwrap();
        put(&f, "b/node_modules/x.js", "x");
        let t3 = s.take().unwrap();
        let left = s.back(&t3, &t2, None).unwrap();
        assert!(f.join("b/node_modules/x.js").is_file() && left.contains(&"b".to_string()), "{:?}", left);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[cfg(windows)]
    fn link(to: &Path, at: &Path) -> bool {
        hidden(Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(to)).output().is_ok_and(|o| o.status.success())
    }
    #[cfg(unix)]
    fn link(to: &Path, at: &Path) -> bool {
        std::os::unix::fs::symlink(to, at).is_ok()
    }

    #[test]
    fn a_message_finds_its_point() {
        let b = json!({"list": [{"at": 100, "tree": "a"}, {"at": 200, "tree": "b"}, {"at": 400, "tree": "c"}]});
        let asked = [105, 210, 300, 401];
        let t = |at| point_of(&b, &asked, at).map(|p| str_of(p, "tree").to_string());
        assert_eq!((t(105).as_deref(), t(210).as_deref(), t(300).as_deref(), t(401).as_deref()), (Some("a"), Some("b"), None, Some("c")));
        // before the first point nothing was kept
        assert!(point_of(&b, &[50, 105], 50).is_none());
    }
}
