// What a worker's own copy begins with (git folders): what the project's folder holds at that moment, not only what was committed.
// Work that was applied stands in the folder without a commit, and a new project may have none of its files committed: a copy of the
// last commit would then be old, or empty, and the worker could not do its task.
//   how        the folder's files as a commit on top of HEAD that only the worker's branch holds. The folder, its index and its
//              branches are not touched: the list is made in an index of its own under Vabrik's state
//   left out   files that hold keys by their name, files above ONE, the largest ones when all together are above BYTES or FILES, what
//              .gitignore names, folders that programs fill by themselves (points.rs NOT), other repositories inside, links. The
//              worker is told which, and where they lie
//   not for    a role on another PC and one in the cloud: only what was committed ever leaves this PC (nodes.rs, cloudwork.rs)
//   a corner   `.scratch` in the copy, for what is only the worker's own (a script that tries something, a picture it looks at): its file
//              tools reach no place outside the copy. Git never sees it, so nothing of it becomes part of the work; it goes with the copy
// The worker's diff is counted from this commit, so it shows the worker's own changes only; a pull request is that diff on top of what
// the host has (pulls.rs), so nothing of this commit goes there.
use crate::util::*;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

const ONE: u64 = 50 << 20;
const BYTES: u64 = 500 << 20;
const FILES: usize = 20_000;
/// that many of the files left out are named to the worker
const NAMED: usize = 12;

/// the worker's own corner, and the line that keeps git from seeing it (it hides itself as well)
const CORNER: &str = ".scratch";
const UNSEEN: &str = "*\n";
/// makes the corner in a copy that has no such folder of the project's own
pub fn corner(copy: &Path) {
    let d = copy.join(CORNER);
    if !d.exists() && std::fs::create_dir(&d).is_ok() {
        let _ = std::fs::write(d.join(".gitignore"), UNSEEN);
    }
}
/// what the worker is told of it
pub fn corner_say(copy: &Path) -> &'static str {
    if std::fs::read_to_string(copy.join(CORNER).join(".gitignore")).is_ok_and(|t| t == UNSEEN) {
        "What is only for yourself (a script that tries something, a picture you look at) goes into the folder .scratch there: your file tools reach no place outside your working folder, and nothing in .scratch becomes part of the work. "
    } else {
        ""
    }
}

pub struct AsIs {
    pub commit: String,
    /// what is not in it: the first few by name, and how many there are
    pub left: Vec<String>,
    pub out: usize,
}

/// one after the other: several workers begin at the same moment, and they share the list
static ONE_BY_ONE: Mutex<()> = Mutex::new(());

fn run(cfg: &Config, args: &[&str], folder: &Path, index: &Path, input: &[u8]) -> Result<Vec<u8>, String> {
    let mut c = Command::new(&cfg.git);
    c.arg("-c").arg("core.quotepath=off").arg("-c").arg("core.longpaths=true").args(args).current_dir(folder);
    apply_clean_env(&mut c, cfg);
    c.env("GIT_INDEX_FILE", index).env("GIT_OPTIONAL_LOCKS", "0").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in [("GIT_AUTHOR_NAME", "Vabrik"), ("GIT_AUTHOR_EMAIL", "vabrik@localhost"), ("GIT_COMMITTER_NAME", "Vabrik"), ("GIT_COMMITTER_EMAIL", "vabrik@localhost")] {
        c.env(k, v);
    }
    hidden(&mut c);
    let mut p = c.spawn().map_err(|e| format!("git did not start: {}", e))?;
    let mut i = p.stdin.take().unwrap();
    let out = std::thread::scope(|s| {
        s.spawn(move || {
            let _ = i.write_all(input);
        });
        p.wait_with_output()
    })
    .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(400).collect()) }
}
fn line(b: Vec<u8>) -> String {
    String::from_utf8_lossy(&b).trim().to_string()
}
fn size(n: u64) -> String {
    if n >= 1 << 20 { format!("{} MB", n >> 20) } else { format!("{} KB", (n >> 10).max(1)) }
}
/// the new and changed files that go with it, and those that stay out (with why)
fn sort_out(mut l: Vec<(String, u64)>, one: u64, bytes: u64, files: usize) -> (Vec<String>, Vec<String>) {
    // (the small ones first: what is too much is taken from the large end)
    l.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let (mut take, mut out, mut sum) = (vec![], vec![], 0u64);
    for (f, n) in l {
        if crate::pulls::key_file(&f) {
            out.push(format!("{} (it holds keys)", f));
        } else if n > one || sum + n > bytes || take.len() >= files {
            out.push(format!("{} ({})", f, size(n)));
        } else {
            sum += n;
            take.push(f);
        }
    }
    out.reverse();
    (take, out)
}

/// the folder as it is, as a commit; the last commit itself when nothing differs
pub fn as_is(cfg: &Config, folder: &Path) -> Result<AsIs, String> {
    let _turn = ONE_BY_ONE.lock().unwrap_or_else(|e| e.into_inner());
    let work = normalize(folder);
    let dir = cfg.state_dir.join("asis");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // (kept from one time to the next: it knows which files are as they were, so that they need not be read again)
    let index: PathBuf = dir.join(crate::points::name_of(&work));
    // (a lock of before is from a git that was ended in the middle: here one goes after the other)
    let _ = std::fs::remove_file(index.with_file_name(format!("{}.lock", index.file_name().unwrap_or_default().to_string_lossy())));
    let g = |args: &[&str], input: &[u8]| run(cfg, args, folder, &index, input);
    if g(&["read-tree", "-m", "HEAD"], b"").is_err() {
        let _ = std::fs::remove_file(&index);
        g(&["read-tree", "HEAD"], b"")?;
    }
    // (it says no when a file differs, which is what is looked for next)
    let _ = g(&["update-index", "-q", "--refresh"], b"");
    let listed = g(&["ls-files", "-s", "-z"], b"")?;
    let listed: Vec<(&str, &str)> = listed.split(|b| *b == 0).filter_map(|b| std::str::from_utf8(b).ok()?.split_once('\t')).collect();
    let known: HashSet<&str> = listed.iter().map(|x| x.1).collect();
    // (a repository inside that git knows as a submodule: a copy has only its empty folder)
    let mut left: Vec<String> = listed.iter().filter(|x| x.0.starts_with("160000 ")).map(|x| format!("{}/ (a repository of its own, a submodule)", x.1)).collect();
    // (a worker's copy lies in one of Vabrik's own folders: there that one is no reason to leave a file out)
    let own: Vec<PathBuf> = [&cfg.state_dir, &cfg.sessions_dir, &cfg.logs_dir].iter().map(|p| normalize(p)).filter(|o| !inside(&work, o)).collect();
    let mut args: Vec<String> = ["ls-files", "-z", "-o", "-m", "-d", "--exclude-standard"].map(String::from).into();
    args.extend(crate::points::NOT.lines().map(|x| format!("--exclude={}", x)));
    let list = g(&args.iter().map(String::as_str).collect::<Vec<_>>(), b"")?;
    let (mut gone, mut there, mut seen, mut ways) = (vec![], vec![], HashSet::new(), HashMap::new());
    for f in list.split(|b| *b == 0).filter_map(|b| std::str::from_utf8(b).ok()) {
        // (another repository inside is "sub/"; the file with the gate of a Google role is Vabrik's own)
        if f.is_empty() || f.ends_with('/') || f.eq_ignore_ascii_case(".agents/hooks.json") || !seen.insert(f) {
            continue;
        }
        let at = work.join(f);
        match std::fs::symlink_metadata(&at) {
            Err(_) if known.contains(f) => gone.push(f.to_string()),
            Ok(m) if m.is_file() && !own.iter().any(|o| inside(&at, o)) && crate::points::straight(&work, f, &mut ways) => there.push((f.to_string(), m.len())),
            _ => {}
        }
    }
    let (mut take, out) = sort_out(there, ONE, BYTES, FILES);
    left.extend(out);
    let z = |l: &[String]| l.iter().flat_map(|r| r.bytes().chain([0])).collect::<Vec<u8>>();
    if !gone.is_empty() {
        g(&["update-index", "-z", "--force-remove", "--stdin"], &z(&gone))?;
    }
    if !take.is_empty() && g(&["update-index", "-z", "--add", "--replace", "--stdin"], &z(&take)).is_err() {
        // one that another program holds must not cost the others
        take.retain(|r| std::fs::File::open(work.join(r)).is_ok_and(|mut f| std::io::Read::read(&mut f, &mut [0; 1]).is_ok()));
        g(&["update-index", "-z", "--add", "--replace", "--stdin"], &z(&take))?;
    }
    let tree = line(g(&["write-tree"], b"")?);
    let head = line(g(&["rev-parse", "HEAD"], b"")?);
    let commit = if tree == line(g(&["rev-parse", "HEAD^{tree}"], b"")?) { head } else { line(g(&["commit-tree", &tree, "-p", "HEAD", "-m", "Vabrik: the project's folder as it was"], b"")?) };
    Ok(AsIs { commit, out: left.len(), left: left.into_iter().take(NAMED).collect() })
}

/// what the worker is told about its copy
pub fn say(left: &[String], out: usize) -> String {
    let mut s = String::from("It began with what the project's folder held at that moment, also what was not committed. ");
    if out > 0 {
        let more = out.saturating_sub(left.len());
        s.push_str(&format!("Not in your copy: {}{}. If you need one of them, say so in your report. ", left.join(", "), if more > 0 { format!(" and {} more", more) } else { String::new() }));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    /// a submodule is an empty folder in a copy: the worker hears of it
    #[test]
    fn a_submodule_is_named() {
        let (cfg, d, repo) = crate::saved::tests::place("within");
        let head = line(crate::chain::git(&cfg, &["rev-parse", "HEAD"], &repo).unwrap());
        std::fs::create_dir(repo.join("lib")).unwrap();
        crate::chain::git(&cfg, &["update-index", "--add", "--cacheinfo", &format!("160000,{},lib", head)], &repo).unwrap();
        crate::chain::git(&cfg, &["commit", "-q", "-m", "lib"], &repo).unwrap();
        let a = as_is(&cfg, &repo).unwrap();
        assert_eq!((a.out, a.left), (1, vec!["lib/ (a repository of its own, a submodule)".to_string()]));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn what_is_too_much_and_what_holds_keys_stays_out() {
        let l = |a: &[(&str, u64)]| a.iter().map(|(f, n)| (f.to_string(), *n)).collect::<Vec<_>>();
        let (take, out) = sort_out(l(&[("a.gd", 10), (".env", 5), ("big.exe", 900), ("b/c.gd", 20), ("deploy.pem", 1)]), 500, 1000, 9);
        assert_eq!((take, out), (vec!["a.gd".to_string(), "b/c.gd".into()], vec!["big.exe (1 KB)".to_string(), ".env (it holds keys)".into(), "deploy.pem (it holds keys)".into()]));
        // the largest ones go first when it is too much together, or too many
        assert_eq!(sort_out(l(&[("x", 400), ("y", 300), ("z", 200)]), 500, 600, 9), (vec!["z".to_string(), "y".into()], vec!["x (1 KB)".to_string()]));
        assert_eq!(sort_out(l(&[("x", 4), ("y", 3), ("z", 2)]), 500, 600, 1), (vec!["z".to_string()], vec!["x (1 KB)".to_string(), "y (1 KB)".into()]));
        let s = say(&["x (117 MB)".into()], 3);
        assert!(s.contains("Not in your copy: x (117 MB) and 2 more.") && !say(&[], 0).contains("Not in"), "{}", s);
    }
}
