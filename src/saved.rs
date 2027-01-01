// What a worker wrote is saved on its branch by Vabrik, never by the model, and a copy goes only when everything in it is saved. A git that
// failed here once (a lock left over, a repository begun inside, a signing key that did not answer) took the whole piece with the copy, and
// the piece was called done (31 Dec 2026). So: what stands in the way goes first, then git is asked what is left, and what is left is said.
use crate::chain::git;
use crate::util::*;
use serde_json::json;
use std::path::Path;

/// the file with the gate of a Google role: Vabrik's own, no part of anybody's work
const GATE: &str = ":(exclude).agents/hooks.json";

/// Windows' own names (a "> nul" in a shell makes such a file): no file of a project can have one, and git cannot take it in
fn device(path: &str) -> bool {
    let n = path.trim_end_matches('/').rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("").to_ascii_lowercase();
    cfg!(windows) && (matches!(n.as_str(), "con" | "prn" | "aux" | "nul") || n.len() == 4 && (n.starts_with("com") || n.starts_with("lpt")) && n.ends_with(|c: char| c.is_ascii_digit()))
}
/// what in a copy is on no list of git's yet
fn left(cfg: &Config, copy: &Path) -> Result<Vec<String>, String> {
    let o = git(cfg, &["status", "--porcelain", "-z", "--no-renames", "--untracked-files=normal", "--ignore-submodules=dirty", "--", ".", GATE], copy)?;
    Ok(String::from_utf8_lossy(&o).split('\0').filter(|l| l.as_bytes().get(1).is_some_and(|b| *b != b' ')).filter_map(|l| l.get(3..)).filter(|p| !device(p)).map(String::from).collect())
}
/// Repositories that were begun inside the copy (a starter kit brings one of its own). Git would take such a one in as a mere link, or not at
/// all, and its files would be missing: its .git goes aside into the worker's corner, so the files are part of the work. One that the project
/// itself has there (`base`) stays what it is
fn begun(cfg: &Config, copy: &Path, base: &str) -> Vec<String> {
    let list = |a: &[&str]| git(cfg, a, copy).map(|o| String::from_utf8_lossy(&o).split('\0').filter(|x| !x.is_empty()).map(String::from).collect::<Vec<_>>()).unwrap_or_default();
    let mut out: Vec<String> = vec![];
    // (inside one there can be another)
    for _ in 0..5 {
        let links: Vec<String> = list(&["ls-files", "-s", "-z"]).iter().filter(|l| l.starts_with("160000 ")).filter_map(|l| l.split_once('\t').map(|x| x.1.to_string())).collect();
        let new = list(&["ls-files", "-z", "-o", "--exclude-standard"]).into_iter().filter_map(|f| f.strip_suffix('/').map(String::from));
        let mut n = 0;
        for f in new.chain(links.iter().cloned()).collect::<Vec<_>>() {
            let g = copy.join(&f).join(".git");
            if !g.is_dir() || git(cfg, &["ls-tree", "-z", base, "--", &f], copy).map_or(true, |o| o.starts_with(b"160000 ")) {
                continue;
            }
            let name = format!("git-of-{}-{}", f.replace('/', "-"), rand_hex(2));
            let to = if crate::asis::corner_say(copy).is_empty() { copy.with_file_name(format!("{}-{}", copy.file_name().unwrap_or_default().to_string_lossy(), name)) } else { copy.join(".scratch").join(name) };
            if std::fs::rename(&g, &to).is_ok() {
                if links.contains(&f) {
                    let _ = git(cfg, &["update-index", "--force-remove", "--", &f], copy);
                }
                out.push(f);
                n += 1;
            }
        }
        if n == 0 {
            break;
        }
    }
    out
}

/// Everything in the copy goes onto git's list, and Err says what does not. Ok: the repositories that were begun inside. `gate`: the file of
/// a Google role stays out
pub fn take(cfg: &Config, copy: &Path, base: &str, gate: bool) -> Result<Vec<String>, String> {
    let inner = begun(cfg, copy, base);
    let add: &[&str] = if gate { &["add", "-A", "--", ".", GATE] } else { &["add", "-A"] };
    let mut e = git(cfg, add, copy).err();
    if e.is_some() {
        // (a git that was ended in the middle leaves its lock, and nobody is at work in this copy any more)
        let lock = git(cfg, &["rev-parse", "--git-path", "index.lock"], copy).map(|o| copy.join(crate::os::native(String::from_utf8_lossy(&o).trim())));
        if let Some(l) = lock.ok().filter(|l| l.is_file()) {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let _ = std::fs::remove_file(l);
        }
        // (one file that cannot be read must not cost the others)
        e = git(cfg, &[&["add", "--ignore-errors"][..], &add[1..]].concat(), copy).err();
    }
    match (left(cfg, copy)?, e) {
        (l, _) if l.is_empty() => Ok(inner),
        (l, e) => Err(format!("{}{}{}", l[..l.len().min(3)].join(", "), if l.len() > 3 { format!(" and {} more", l.len() - 3) } else { String::new() }, e.map(|e| format!(": {}", crate::projects::one_line(&e, 200))).unwrap_or_default())),
    }
}
/// ... and becomes a commit on the copy's branch
pub fn save(cfg: &Config, copy: &Path, base: &str, msg: &str, gate: bool) -> Result<Vec<String>, String> {
    let took = take(cfg, copy, base, gate);
    if !git(cfg, &["diff", "--cached", "--name-only"], copy)?.is_empty() {
        let hooks = format!("core.hooksPath={}", cfg.state_dir.join("no-hooks").to_string_lossy());
        git(cfg, &["-c", "user.name=Vabrik", "-c", "user.email=vabrik@localhost", "-c", "commit.gpgsign=false", "-c", &hooks, "commit", "-q", "--no-verify", "-m", msg], copy)?;
    }
    took
}

/// the repositories that were begun inside a worker's copy, for the one who reads its report
pub fn begun_too(be: &std::sync::Arc<crate::core::Shared>, pid: &str, sub: &str, l: Vec<String>) {
    if !l.is_empty() {
        be.sub_update(pid, sub, |s| s["worktree"]["inner"] = json!(s["worktree"]["inner"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).chain(l).collect::<Vec<_>>()));
    }
}

/// how Vabrik has git write a change that it puts on elsewhere: how the person likes to look at one (colours, another program, no a/ and b/)
/// does not count there
const PLAIN: [&str; 9] = ["--no-ext-diff", "--no-color", "--no-textconv", "--submodule=short", "--src-prefix=a/", "--dst-prefix=b/", "-U3", "--binary", "--full-index"];
/// that change in a file of its own, however large it is (`git` hands back 32 MB at most). Ok(false): there is none
pub fn patch(cfg: &Config, what: &[&str], cwd: &Path, file: &Path) -> Result<bool, String> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let to = format!("--output={}", file.to_string_lossy());
    git(cfg, &[&["diff"][..], &PLAIN, &[to.as_str()], what].concat(), cwd)?;
    std::fs::metadata(file).map(|m| m.len() > 0).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::PathBuf;

    /// a folder of its own for one test, with a repository `repo` that has one commit (a.txt), and Vabrik's state beside it
    pub(crate) fn place(tag: &str) -> (Config, PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("vb-{}-{}-{}", tag, std::process::id(), rand_hex(3)));
        let repo = d.join("repo");
        for x in ["repo", "state", "sessions", "logs"] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        let cfg = Config::load(&|k| match k {
            "QD_TEST" => Some("1".to_string()),
            "QD_CLAUDE_AUTOCHECK" => Some("0".into()),
            "QD_CARDS" | "QD_SESSIONS" | "QD_STATE" | "QD_WORKSPACE" | "QD_AGENT_DIR" => Some(d.join(k[3..].to_lowercase()).to_string_lossy().into_owned()),
            _ => None,
        });
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Test"], &["config", "user.email", "test@localhost"], &["config", "commit.gpgsign", "false"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
            git(&cfg, a, &repo).unwrap();
        }
        (cfg, d, repo)
    }
    /// the project of the test that runs on this thread: what is at work is kept by project, and tests run side by side
    pub(crate) fn pid() -> &'static str {
        thread_local!(static P: &'static str = format!("p{}", rand_hex(6)).leak());
        P.with(|p| *p)
    }
    /// Vabrik with one project in that repository. Its tests and its judge are off
    pub(crate) fn team(mut cfg: Config, repo: &Path) -> crate::core::Backend {
        cfg.gh.clear();
        let (be, _) = crate::core::Shared::new(cfg);
        let mut rec = json!({"id": pid(), "name": "Shop", "folder": repo.to_string_lossy(), "architect": {"provider": "local", "id": "gone"}, "thinking": "off", "boundary": {"mode": "local-only", "providers": []}, "contracts": {},
            "testing": "off", "judging": "off", "brief": "", "created": 1, "updated": 1});
        for k in ["roster", "sessions", "subs", "refused", "files", "dispatches", "escalations", "egress", "signoffs", "board", "decisions", "briefProposals"] {
            rec[k] = json!([]);
        }
        be.lock().projects.recs.insert(pid().into(), rec);
        be
    }
    pub(crate) fn rec(be: &crate::core::Backend) -> Value {
        be.lock().projects.recs[pid()].clone()
    }
    /// a worker of it that is through, with a copy of its own in which `files` were written
    pub(crate) fn worker(be: &crate::core::Backend, repo: &Path, id: &str, files: &[(&str, &str)]) -> PathBuf {
        let at = be.cfg.state_dir.join("worktrees").join(pid()).join(id);
        let branch = format!("od/{}", id);
        git(&be.cfg, &["worktree", "add", "-q", "-b", &branch, &at.to_string_lossy(), "HEAD"], repo).unwrap();
        let base = String::from_utf8_lossy(&git(&be.cfg, &["rev-parse", "HEAD"], repo).unwrap()).trim().to_string();
        for (f, t) in files {
            std::fs::write(at.join(f), t).unwrap();
        }
        save(&be.cfg, &at, &base, "work", false).unwrap();
        let l: Vec<Value> = files.iter().map(|f| json!({"path": f.0, "change": "changed"})).collect();
        let s = json!({"id": id, "parent": "chat-1", "role": "coder", "status": "done", "kind": "delegate", "task": "make it", "report": "made", "permission": "run", "model": {"provider": "local", "id": "gone"}, "modelLabel": "Gone",
            "worktree": {"path": at.to_string_lossy(), "branch": branch, "base": base}, "changed": l, "applied": null, "created": 1, "started": 1, "ended": 2});
        be.lock().projects.recs.get_mut(pid()).unwrap()["subs"].as_array_mut().unwrap().push(s);
        at
    }
    /// until that is so, twenty seconds at most
    pub(crate) fn until(f: impl Fn() -> bool) -> bool {
        (0..400).any(|_| f() || { std::thread::sleep(std::time::Duration::from_millis(50)); false })
    }
    fn copy(cfg: &Config, d: &Path, repo: &Path) -> (PathBuf, String) {
        let c = d.join("state").join("worktrees").join("w-1");
        git(cfg, &["worktree", "add", "-q", "-b", "od/w-1", &c.to_string_lossy(), "HEAD"], repo).unwrap();
        crate::asis::corner(&c);
        (c, String::from_utf8_lossy(&git(cfg, &["rev-parse", "HEAD"], repo).unwrap()).trim().to_string())
    }
    fn on_branch(cfg: &Config, repo: &Path) -> Vec<String> {
        String::from_utf8_lossy(&git(cfg, &["ls-tree", "-r", "--name-only", "od/w-1"], repo).unwrap()).lines().map(String::from).collect()
    }

    /// a repository begun inside, a lock that was left over, a key that signs nothing: the files are on the branch all the same
    #[test]
    fn everything_a_worker_wrote_is_on_its_branch() {
        let (cfg, d, repo) = place("saved");
        let (c, base) = copy(&cfg, &d, &repo);
        for (k, v) in [("commit.gpgsign", "true"), ("gpg.program", "no-such-program")] {
            git(&cfg, &["config", k, v], &repo).unwrap();
        }
        for (f, t) in [("own.txt", "x\n"), ("web/page.html", "<p>\n"), ("kit/deep/b.txt", "b\n"), ("kit/c.txt", "c\n")] {
            std::fs::create_dir_all(c.join(f).parent().unwrap()).unwrap();
            std::fs::write(c.join(f), t).unwrap();
        }
        // one without a commit, and one that brings its own, with another inside
        git(&cfg, &["init", "-q"], &c.join("web")).unwrap();
        for i in ["kit/deep", "kit"] {
            git(&cfg, &["init", "-q"], &c.join(i)).unwrap();
            git(&cfg, &["add", "-A"], &c.join(i)).unwrap();
            git(&cfg, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "kit"], &c.join(i)).unwrap();
        }
        let lock = String::from_utf8_lossy(&git(&cfg, &["rev-parse", "--git-path", "index.lock"], &c).unwrap()).trim().to_string();
        std::fs::write(c.join(lock), "").unwrap();
        let mut inner = save(&cfg, &c, &base, "work", false).unwrap();
        inner.sort();
        assert_eq!(inner, ["kit", "kit/deep", "web"]);
        assert_eq!(on_branch(&cfg, &repo), ["a.txt", "kit/c.txt", "kit/deep/b.txt", "own.txt", "web/page.html"]);
        assert!(left(&cfg, &c).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
    /// what cannot be saved is said, and the rest is saved
    #[test]
    fn what_is_not_saved_is_said() {
        let (cfg, d, repo) = place("unsaved");
        let (c, base) = copy(&cfg, &d, &repo);
        std::fs::write(c.join("good.txt"), "x\n").unwrap();
        std::fs::write(c.join("held.txt"), "y\n").unwrap();
        #[cfg(windows)]
        let hold = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 0).open(c.join("held.txt")).unwrap();
        #[cfg(not(windows))]
        std::fs::set_permissions(c.join("held.txt"), std::os::unix::fs::PermissionsExt::from_mode(0)).unwrap();
        let e = save(&cfg, &c, &base, "work", false).unwrap_err();
        assert!(e.starts_with("held.txt") && on_branch(&cfg, &repo) == ["a.txt", "good.txt"], "{}", e);
        #[cfg(windows)]
        drop(hold);
        let _ = std::fs::remove_dir_all(&d);
    }
    /// a change of 34 MB, in a repository whose owner likes diffs another way
    #[test]
    fn a_change_is_written_whole_however_the_person_likes_to_see_one() {
        let (cfg, d, repo) = place("patch");
        let (c, base) = copy(&cfg, &d, &repo);
        for (k, v) in [("diff.noprefix", "true"), ("color.ui", "always"), ("diff.external", "no-such-program"), ("diff.context", "0")] {
            git(&cfg, &["config", k, v], &repo).unwrap();
        }
        let mut n = 1u64;
        let big: Vec<u8> = (0..34 << 17).flat_map(|_| {
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            n.to_le_bytes()
        }).collect();
        std::fs::write(c.join("big.bin"), &big).unwrap();
        std::fs::write(c.join("a.txt"), "two\n").unwrap();
        save(&cfg, &c, &base, "work", false).unwrap();
        let f = d.join("p").join("x.patch");
        assert_eq!(patch(&cfg, &[&base, "od/w-1"], &repo, &f), Ok(true));
        git(&cfg, &["apply", "--index", &f.to_string_lossy()], &repo).unwrap();
        assert!(std::fs::read(repo.join("big.bin")).unwrap() == big && std::fs::read_to_string(repo.join("a.txt")).unwrap().trim() == "two");
        assert_eq!(patch(&cfg, &["od/w-1", "od/w-1"], &repo, &f), Ok(false));
        let _ = std::fs::remove_dir_all(&d);
    }
}
