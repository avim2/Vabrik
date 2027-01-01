// What of a chat's folder is closed to its model. The one place where that is decided: for a file the model names (way.rs, allowed), for
// the files it is told of or that are searched for it (mod.rs, files) and for a new one that is written (way.rs, write_new).
use super::*;
use serde_json::json;

pub struct Shut {
    /// the model belongs to a company: nothing that must stay on this PC
    pub away: bool,
    /// the folder of the chat, as typed and as it really is
    home: PathBuf,
    base: PathBuf,
    /// what Vabrik keeps for itself (chats, projects, memories, keys), under every name it has
    own: Vec<PathBuf>,
    /// the git copy this role works in lies in there, and it alone is open (state\worktrees\<project>\<role>)
    copy: Vec<PathBuf>,
    /// for a company's model: the folders that stay here, and other projects in this folder that are closed to it
    stay: Vec<PathBuf>,
}
/// a folder as typed and as it really is
fn both(p: &Path) -> Vec<PathBuf> {
    [Some(normalize(p)), realpath(p).ok()].into_iter().flatten().collect()
}
/// (what is open to somebody; what is closed asks `util::under`, for which capitals do not count)
fn holds(p: &Path, d: &Path) -> bool {
    same_path(p, d) || inside(p, d)
}
fn rest(p: &Path, d: &Path) -> PathBuf {
    p.components().skip(d.components().count()).collect()
}
impl Shut {
    /// `work`: the folder it works for, which is another one than `cwd` for a role with a copy of it; `closed`: other projects that a
    /// company's model must not see (chats.rs, closed_to)
    pub fn new(cfg: &Config, cwd: &Path, work: &Path, away: bool, closed: &[PathBuf]) -> Shut {
        let home = normalize(cwd);
        let base = realpath(cwd).unwrap_or_else(|_| home.clone());
        let own: Vec<PathBuf> = [cfg.state_dir.clone(), cfg.llm_root.join("state")].iter().flat_map(|p| both(p)).collect();
        let copies: Vec<PathBuf> = own.iter().map(|o| o.join("worktrees")).collect();
        let copy = [&home, &base].into_iter().filter_map(|p| {
            let c = copies.iter().find(|c| inside(p, c))?;
            let n = c.components().count() + 2;
            (p.components().count() >= n).then(|| p.components().take(n).collect())
        }).collect();
        let mut stay = vec![];
        if away {
            stay = cfg.local_only_roots.iter().chain(closed).flat_map(|p| both(p)).collect();
            // (in the copy of a folder they have another place)
            for w in both(work).iter().filter(|w| !same_path(w, &home) && !same_path(w, &base)) {
                let l: Vec<PathBuf> = stay.iter().filter(|s| inside(s, w)).map(|s| rest(s, w)).collect();
                stay.extend(l.iter().flat_map(|r| [home.join(r), base.join(r)]));
            }
        }
        Shut { away, home, base, own, copy, stay }
    }
    /// why the model may not have this file or folder in the chat's folder, as typed and as it really is. None: it may
    pub fn why(&self, full: &Path, real: &Path) -> Option<&'static str> {
        if !holds(full, &self.home) || !holds(real, &self.base) {
            return Some("This place is outside the chat's folder.");
        }
        let secret = |p: &Path, d: &Path| {
            let r = rest(p, d);
            crate::egress::secret_place(&r) || crate::egress::secret_name(&r.to_string_lossy()).is_some()
        };
        if self.keeps(full) || self.keeps(real) {
            return Some("This place is closed to models.");
        }
        if secret(full, &self.home) || secret(real, &self.base) {
            return Some("This is closed to models: by its name it holds a password or a key, or it belongs to Git or to a model's own program. Under another name it can be read.");
        }
        self.stay.iter().any(|s| under(full, s) || under(real, s)).then_some("This folder stays on this PC.")
    }
    /// does this lie in what Vabrik keeps for itself?
    pub fn keeps(&self, p: &Path) -> bool {
        self.own.iter().any(|o| under(p, o)) && !self.copy.iter().any(|c| holds(p, c))
    }
    /// the same for grep and find of a local model, which look through the files themselves (extensions\search.ts)
    pub fn told(&self) -> Value {
        let l = |l: &[PathBuf]| l.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>();
        json!({"own": l(&self.own), "copy": l(&self.copy)})
    }
    pub fn home(&self) -> &Path {
        &self.home
    }
    /// what a file in the chat's folder is called in an answer
    pub fn name(&self, real: &Path) -> String {
        rest(real, &self.base).to_string_lossy().into_owned()
    }
    /// the chat's folder as it really is, for places in it that no link leads to
    pub fn base(&self) -> &Path {
        &self.base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolbox::{docs::sample, test_dir, way};
    use serde_json::json;

    fn put(d: &Path, l: &[&str]) {
        for f in l {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, format!("the submarine of {}\n", f)).unwrap();
        }
    }
    fn link(at: &Path, to: &Path) {
        crate::os::way_to(at, to);
        assert!(at.is_dir(), "the link was not made");
    }
    fn names(ws: &Path, s: &Shut) -> Vec<String> {
        files(ws, 100, s, &|| false).into_iter().map(|f| f.name.replace('\\', "/")).collect()
    }

    /// the list and a named file ask the same: what one shuts out the other does not show
    #[test]
    fn what_vabrik_keeps_is_in_no_list() {
        let d = test_dir("shut");
        let own = ["app/state/talk.jsonl", "app/state/projects/p2.json", "app/state/known/apart/p2.json", "app/state/worktrees/p1/r1/a.csv", "state/notes.md"];
        let all = ["a.txt", "app/b.txt", "kept/c.txt", "other/d.txt", "keys/e.txt", "stately/f.txt"];
        put(&d, &own);
        put(&d, &all);
        // the state folder as it is, by another name (a link), and the one beside the models
        link(&d.with_extension("link"), &d.join("app"));
        // (Linux: another place, which is not there)
        let other = if cfg!(windows) { d.join("APP\\State") } else { d.join("app/state") };
        for state in [d.join("app").join("state"), d.with_extension("link").join("state"), other] {
            let mut c = sample::cfg(&d);
            (c.state_dir, c.llm_root, c.local_only_roots) = (state.clone(), d.clone(), vec![d.join("kept")]);
            for (away, want) in [(false, vec!["a.txt", "app/b.txt", "kept/c.txt", "other/d.txt", "stately/f.txt"]), (true, vec!["a.txt", "app/b.txt", "stately/f.txt"])] {
                let s = Shut::new(&c, &d, &d, away, &[d.join("other")]);
                assert_eq!(names(&d, &s), want, "{} {}", state.display(), away);
                for f in own.iter().chain(&all) {
                    assert_eq!(way::allowed(&c, &[], f, &s).is_ok(), want.contains(f), "{} {} {}", f, state.display(), away);
                }
            }
            in_folder(&c, &d, |h| {
                let a = way::call("find_passages", &json!({"words": "submarine"}), &Here { chats: &Vec::new, ..h.clone() }).map(|a| a.text).unwrap_or_else(|e| e);
                assert!(a.contains("stately") && !["talk.jsonl", "p2", "notes", "worktrees"].iter().any(|w| a.contains(w)), "{}", a);
            });
            // a chat in one of its folders gets nothing at all
            let at = state.join("known");
            let s = Shut::new(&c, &at, &at, false, &[]);
            assert!(names(&at, &s).is_empty() && way::allowed(&c, &[], "apart/p2.json", &s).is_err());
        }
        let _ = std::fs::remove_dir(d.with_extension("link"));
        std::fs::remove_dir_all(d).unwrap();
    }

    /// a role with a git copy of the project works in Vabrik's own folder: that copy is open to it, and nothing beside it
    #[test]
    fn a_role_has_its_own_copy_and_no_other() {
        let d = test_dir("copy");
        let c = sample::cfg(&d);
        let all = c.state_dir.join("worktrees");
        let (mine, work) = (all.join("p1").join("r1"), d.join("work"));
        put(&mine, &["a.csv", "sub/b.txt", "inner/c.txt", ".git/x"]);
        std::fs::write(mine.join("a.csv"), "a,b\n1,2\n").unwrap();
        put(&all, &["p1/r2/z.txt", "p1/r1.patch", "p2/r1/z.txt"]);
        put(&c.state_dir, &["talk.jsonl", "testpacks/tp-1/01-sum/TASK.md", "testpacks/tp-1/01-sum/check.cmd", "holdouts/p1/t1/check.py"]);
        put(&work, &["inner/c.txt"]);
        let s = Shut::new(&c, &mine, &work, false, &[]);
        assert_eq!(names(&mine, &s), ["a.csv", "inner/c.txt", "sub/b.txt"]);
        in_folder(&c, &mine, |h| {
            let of = |t: &str, q: Value| way::call(t, &q, h).map(|a| a.text).unwrap_or_else(|e| e);
            assert!(of("open_document", json!({"file": "sub/b.txt"})).contains("submarine"));
            assert!(of("ask_table", json!({"file": "a.csv"})).contains("1 | 2"));
            assert!(of("find_passages", json!({"words": "submarine"})).contains(&crate::os::native("sub/b.txt")));
        });
        assert_eq!(way::write_new(&s, &mine.join("sub").join("b.mp3"), "b.srt", b"x", "", &|_| true).unwrap(), crate::os::native("sub/b.srt"));
        for f in ["../r2/z.txt", "../r1.patch", "../../p2/r1/z.txt", "../../../talk.jsonl", ".git/x"] {
            assert!(way::allowed(&c, &[], f, &s).is_err(), "{}", f);
        }
        // nor by a chat that stands around the copies, or in a copy that became a link to what lies around it
        for at in [all.clone(), all.join("p1"), c.state_dir.clone()] {
            assert!(names(&at, &Shut::new(&c, &at, &at, false, &[])).is_empty(), "{}", at.display());
        }
        // the folder of a run of a test pack holds check.cmd, the known answer of each task (score.rs), so it is closed as a whole, like
        // the hidden checks of a task (holdout.rs), also to a role that works right in it
        for at in ["testpacks/tp-1", "testpacks/tp-1/01-sum", "holdouts/p1/t1"].map(|p| c.state_dir.join(p)) {
            let s = Shut::new(&c, &at, &at, false, &[]);
            assert!(names(&at, &s).is_empty() && ["01-sum/check.cmd", "check.cmd", "TASK.md", "check.py"].iter().all(|f| way::allowed(&c, &[], f, &s).is_err()), "{}", at.display());
        }
        let bad = all.join("p1").join("r3");
        link(&bad, &c.state_dir);
        let s = Shut::new(&c, &bad, &work, false, &[]);
        assert!(names(&bad, &s).is_empty() && way::allowed(&c, &[], "talk.jsonl", &s).is_err());
        let _ = std::fs::remove_dir(bad);
        // what must stay here stays here in the copy too
        let s = Shut::new(&c, &mine, &work, true, &[work.join("inner")]);
        assert_eq!(names(&mine, &s), ["a.csv", "sub/b.srt", "sub/b.txt"]);
        assert!(way::allowed(&c, &[], "inner/c.txt", &s).unwrap_err().contains("stays on this PC"));
        std::fs::remove_dir_all(d).unwrap();
    }

    /// between the look at a place and the reading nobody puts another file there
    #[test]
    fn a_place_stays_what_it_was() {
        let d = test_dir("stays");
        let (ws, out) = (d.join("ws"), d.join("out"));
        put(&ws, &["sub/a.txt", "sub/b.txt"]);
        put(&out, &["a.txt", "b.txt"]);
        let c = sample::cfg(&d);
        let swap = || std::fs::rename(ws.join("sub"), ws.join("old")).map(|_| link(&ws.join("sub"), &out));
        in_folder(&c, &ws, |h| {
            // one that was named is held: its folder cannot be taken away, nor the file itself
            let f = (h.file)("sub/a.txt").unwrap();
            if cfg!(windows) {
                assert!(swap().is_err() && std::fs::rename(&f.path, ws.join("x.txt")).is_err() && std::fs::remove_file(&f.path).is_err());
                drop(f);
                swap().unwrap();
            } else {
                // (Linux lets the folder be taken away: what is open stays the file it was, and a program that is given it gets that one)
                swap().unwrap();
                assert!(std::fs::read_to_string(crate::os::held_at(&f.path, f.held.as_deref())).unwrap().contains("submarine of sub/a.txt"));
            }
            // of those in the list the place is looked at when they are opened
            assert!(std::fs::read_to_string(&h.seen[0].path).unwrap().contains("submarine"), "the link leads there");
            assert!(opened::bytes(&h.seen[0].path).is_err() && docs::mark(&h.seen[0].path).is_none());
            for (t, q) in [("find_passages", json!({"words": "submarine", "where": "files"})), ("code_map", json!({"name": "submarine"}))] {
                let a = way::call(t, &q, h).map(|a| a.text).unwrap_or_else(|e| e);
                assert!(!a.contains("the submarine of"), "{}", a);
            }
        });
        std::fs::remove_dir(ws.join("sub")).or_else(|_| std::fs::remove_file(ws.join("sub"))).unwrap();
        std::fs::remove_dir_all(d).unwrap();
    }
}
