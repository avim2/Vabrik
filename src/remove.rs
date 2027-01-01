// Taking Vabrik off a PC: `vabrik.exe --remove`, which Windows' list of apps starts, and the entry in that list. It takes the program. Chats,
// models and sign-ins go only when they are asked for one by one, and stay where they are otherwise: a later setup in the same folder goes on with them.
//
// What it never does: touch anything outside its folder (projects, the programs of others), delete something in the folder that is not
// Vabrik's (it goes by the list PARTS; a file it does not know stays, and so does a project somebody keeps in app\workspace), or go through a
// link into another place: of a link only the link itself goes. A folder that does not look like an installed Vabrik is refused.
use crate::install::{DESK_EXE, INSTALLED, NAMES, OLD_EXE, closed, gb, mark, names};
use crate::os::{Asks, ask, running};
pub use crate::os::{REAL, list, listed, relist};
use crate::util::{rand_hex, read_json, str_of};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Of {
    Program,
    Chats,
    Models,
    SignIns,
}
use Of::*;

/// what lies in a Vabrik folder and whose it is. The longest name that fits counts; `*` = names that begin like this
const PARTS: &[(&str, Of)] = &[
    ("~od-new", Program),
    ("~od-old", Program),
    ("__pycache__", Program),
    ("Back to normal.cmd", Program),
    ("bench", Program),
    ("bin", Program),
    ("chain", Program),
    ("claude-signin.cmd", Program),
    ("claude-signin.sh", Program),
    ("codex-signin.cmd", Program),
    ("codex-signin.sh", Program),
    ("cpp-tools.cmd", Program),
    ("dl", Program),
    ("lab", Program),
    ("licences.txt", Program),
    ("phone", Program),
    ("pi", Program),
    ("rocm-*", Program),
    ("runtime", Program),
    ("app/extensions", Program),
    ("app/logs", Program),
    // what runs a model stays with the models: without its engine and its card none of them starts
    ("models", Models),
    ("llama.cpp*", Models),
    ("sd.cpp*", Models),
    ("app/cards", Models),
    ("lab/configs.json", Models),
    ("voice", Models),
    ("library", Models),
    ("app/state", Chats),
    // a newer version that was fetched (renew.rs)
    ("app/state/renew", Program),
    ("app/sessions", Chats),
    ("pi/agent", Chats),
    ("state", Chats),
    ("state/claude/.credentials.json", SignIns),
    ("state/claude/.claude.json", SignIns),
    ("state/codex/auth.json", SignIns),
    ("pi/agent/auth.json", SignIns),
    ("app/state/research-keys.json*", SignIns),
    // the browser of "Let models use websites": where somebody is signed in there (web/mod.rs)
    ("app/state/browser", SignIns),
    // this PC's key and the phones and PCs that were paired with it
    ("app/state/nodes", SignIns),
    ("app/state/control", SignIns),
    // the keys for paid services
    ("app/state/service/keys.dat", SignIns),
    // the keys and passes of connected services
    ("app/state/connect/keys.dat", SignIns),
    // the sign-ins that were saved for programs on this PC
    ("app/state/screen/keys.dat", SignIns),
    // the key for notices through Google, and the phones' addresses there
    ("app/state/push", SignIns),
];
fn of(rel: &str) -> Option<Of> {
    // (every account of Claude's has a folder like the first one's: accounts.rs)
    let rel = crate::accounts::as_first(rel);
    let rel = rel.as_str();
    let fits = |p: &str| match p.strip_suffix('*') {
        Some(start) => rel.starts_with(start),
        None => rel == p || rel.strip_prefix(p).is_some_and(|r| r.starts_with('/')),
    };
    PARTS.iter().filter(|p| fits(p.0)).max_by_key(|p| p.0.len()).map(|p| p.1)
}
/// something in there belongs elsewhere than the folder itself
fn mixed(rel: &str) -> bool {
    let rel = crate::accounts::as_first(rel);
    PARTS.iter().any(|p| p.0.strip_prefix(rel.as_str()).is_some_and(|r| r.starts_with('/')))
}

/// what goes along with the program
#[derive(Clone, Copy, Default, Debug)]
pub struct Also {
    pub chats: bool,
    pub models: bool,
    pub signins: bool,
}
impl Also {
    fn takes(&self, o: Of) -> bool {
        match o {
            Program => true,
            Chats => self.chats,
            Models => self.models,
            SignIns => self.signins,
        }
    }
}

/// is that a Vabrik that was installed? Everything here goes by this answer
pub fn ours(dir: &Path) -> Result<(), String> {
    let no = |why: &str| Err(format!("Nothing was removed. {} {}", dir.display(), why));
    if !dir.is_absolute() || dir.parent().is_none() {
        return no("is not a folder of its own.");
    }
    for p in [dir.to_path_buf(), dir.join("desk"), dir.join("app")] {
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_symlink() => return no("is, or holds, a link to another place. Delete it by hand."),
            Ok(m) if m.is_dir() => {}
            _ => return no("holds no installed Vabrik."),
        }
    }
    if !read_json(&dir.join(INSTALLED)).is_some_and(|v| NAMES.contains(&str_of(&v, "program"))) || ![DESK_EXE, OLD_EXE].iter().any(|e| dir.join(e).is_file()) || !dir.join("llmroot.py").is_file() {
        return no("holds no installed Vabrik.");
    }
    if [".git", "desk/.git", "desk/Cargo.toml", "desk/src"].iter().any(|f| dir.join(f).exists()) {
        return no("holds the source of Vabrik, not only the program. Delete it by hand.");
    }
    Ok(())
}

/// one file, one folder with everything in it, or one link without what it leads to
fn gone(p: &Path) -> Result<(), String> {
    let m = match std::fs::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        m => m.map_err(|e| format!("{}: {}", p.display(), e))?,
    };
    let mut n = 0;
    loop {
        // (remove_dir_all does not go through links either)
        let r = if m.is_symlink() { std::fs::remove_dir(p).or_else(|_| std::fs::remove_file(p)) } else if m.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        match r {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if n < 8 => {
                n += 1;
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            Err(e) => return Err(format!("{} could not be deleted: {}", p.display(), e)),
        }
    }
}

/// `rel` with everything in it, as far as `also` says; what stays is noted. True = nothing of it is left
fn clear(dir: &Path, rel: &str, also: Also, stays: &mut Vec<String>) -> Result<bool, String> {
    let p = dir.join(rel);
    let Ok(m) = std::fs::symlink_metadata(&p) else { return Ok(true) };
    let low = rel.to_lowercase();
    if mixed(&low) && m.is_dir() && !m.is_symlink() {
        let mut all = true;
        for n in names(&p)? {
            all &= clear(dir, &format!("{}/{}", rel, n.to_string_lossy()), also, stays)?;
        }
        return Ok(all && std::fs::remove_dir(&p).is_ok());
    }
    if of(&low).is_some_and(|o| also.takes(o)) {
        return gone(&p).map(|_| true);
    }
    // (an empty folder is nothing that anybody keeps)
    if m.is_dir() && !m.is_symlink() && std::fs::remove_dir(&p).is_ok() {
        return Ok(true);
    }
    stays.push(rel.into());
    Ok(false)
}

/// what is left in the folder, one name each
pub fn remove(dir: &Path, also: Also) -> Result<Vec<String>, String> {
    ours(dir)?;
    closed(dir)?;
    let open = running(dir);
    if !open.is_empty() {
        return Err(format!("Nothing was removed. From that folder these are still running: {}. Close Vabrik first.", open.join(", ")));
    }
    let mut stays = vec![];
    {
        let _one = crate::os::alone(&dir.join("~od-lock")).map_err(|e| if e.raw_os_error() == Some(crate::os::BUSY) { "Nothing was removed. A setup is working in that folder.".to_string() } else { format!("Nothing was removed: {}", e) })?;
        let half = |e: String| format!("{}. Part of Vabrik is still there. Close what uses that folder, or restart this PC, and remove it again.", e);
        // what `ours` asks for goes last, so that a removal that was cut off can be started again
        let last = ["desk", "llmroot.py", "~od-lock"];
        for n in names(dir)?.iter().map(|n| n.to_string_lossy().into_owned()).filter(|n| !last.contains(&n.to_lowercase().as_str()) && !n.starts_with(INSTALLED)) {
            clear(dir, &n, also, &mut stays).map_err(half)?;
        }
        let exe = dir.join(DESK_EXE);
        for n in names(&dir.join("desk"))?.into_iter().map(|n| dir.join("desk").join(n)).filter(|n| !crate::util::same_path(n, &exe)).chain([exe.clone(), dir.join("desk"), dir.join("llmroot.py")]) {
            gone(&n).map_err(half)?;
        }
        if stays.is_empty() {
            for n in names(dir)?.iter().filter(|n| n.to_string_lossy().starts_with(INSTALLED)) {
                gone(&dir.join(n)).map_err(half)?;
            }
        } else {
            // the mark stays, so that a later setup takes the folder for the one it is and goes on with what is in it
            mark(dir, false, false).map_err(half)?;
        }
    }
    let _ = std::fs::remove_dir(dir); // (only when it is empty)
    Ok(stays)
}

/// what stays, in words
fn told(dir: &Path, stays: &[String]) -> String {
    if stays.is_empty() {
        return "Vabrik is removed.".into();
    }
    let has = |o: Of| stays.iter().any(|s| of(&s.to_lowercase()) == Some(o));
    let mut v: Vec<String> = [(Chats, "chats and settings"), (Models, "models and voices"), (SignIns, "sign-ins")].into_iter().filter(|x| has(x.0)).map(|x| x.1.into()).collect();
    v.extend(stays.iter().filter(|s| of(&s.to_lowercase()).is_none()).map(|s| if cfg!(windows) { s.replace('/', "\\") } else { s.clone() }));
    format!("Vabrik is removed. In {} there still is: {}. Install Vabrik into that folder again to go on with it, or delete the folder.", dir.display(), v.join(", "))
}

/// bytes of a kind, without what a link leads to
fn size(dir: &Path, o: Of) -> u64 {
    fn walk(p: &Path, rel: &str, o: Of) -> u64 {
        match std::fs::symlink_metadata(p) {
            Ok(m) if m.is_symlink() => 0,
            Ok(m) if m.is_dir() => names(p).unwrap_or_default().iter().map(|n| walk(&p.join(n), &format!("{}/{}", rel, n.to_string_lossy().to_lowercase()), o)).sum(),
            Ok(m) if of(rel) == Some(o) => m.len().max(1),
            _ => 0,
        }
    }
    names(dir).unwrap_or_default().iter().map(|n| walk(&dir.join(n), &n.to_string_lossy().to_lowercase(), o)).sum()
}

// ---------------------------------------------------------------- the questions
/// None = the owner thought better of it
fn questions(dir: &Path) -> Option<Also> {
    if ask(&format!("Remove Vabrik from this PC?\n\n{}\n\nYour projects' own folders are not touched. You are asked about chats, models and sign-ins next.", dir.display()), Asks::Go) != Some(true) {
        return None;
    }
    let one = |o: Of, text: &dyn Fn(u64) -> String| match size(dir, o) {
        0 => Some(false),
        n => ask(&format!("{}\n\nNo: they stay in the folder.", text(n)), Asks::YesNo),
    };
    Some(Also {
        chats: one(Chats, &|_| "Delete your chats and settings too?\n\nThe records of your projects go with them, and work of helpers that was not taken over into a project yet.".into())?,
        models: one(Models, &|n| format!("Delete the models and voices too? They take {}.", gb(n)))?,
        signins: one(SignIns, &|_| "Delete the sign-ins too?\n\nThat is Claude, Codex, the websites you signed in to in Vabrik's browser window, the connected services, the keys of paid services, of search services and of the notices through Google, and the phones and PCs you paired.".into())?,
    })
}

const COPY: &str = "vabrik-remove-";
/// a program cannot delete itself: a copy in the folder for temporary files does it, and that copy goes when it is done
fn from_a_copy(dir: &Path, args: &[String]) -> Result<(), String> {
    let e = |x: std::io::Error| format!("Nothing was removed: {}", x);
    let me = crate::util::my_exe().map_err(e)?;
    let start = |to: &Path| -> std::io::Result<()> {
        // (a new one: a folder that is there already may be somebody else's)
        to.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        std::fs::create_dir(to)?;
        let exe = to.join(format!("vabrik{}", crate::os::EXE));
        std::fs::copy(&me, &exe)?;
        along(&me, to)?;
        let rest = args.iter().filter(|a| ["--quiet", "--chats", "--models", "--sign-ins", "--no-shortcut"].contains(&a.as_str()));
        let mut c = std::process::Command::new(exe);
        c.current_dir(to).args(["--remove", "--dir"]).arg(dir).args(rest);
        if cfg!(unix) {
            // (in the place of this one: it may ask in the terminal, and that belongs to the program in front)
            return Err(crate::os::becomes(&mut c));
        }
        c.args(["--after", &std::process::id().to_string()]).spawn().map(|_| ())
    };
    let mut l = places().into_iter().peekable();
    while let Some(p) = l.next() {
        let to = p.join(format!("{}{}", COPY, rand_hex(8)));
        let Err(x) = start(&to) else { return Ok(()) };
        if x.kind() != std::io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_dir_all(&to);
        }
        // (a folder for temporary files that lets no program run, as some Linux PCs have it)
        if x.kind() != std::io::ErrorKind::PermissionDenied || l.peek().is_none() {
            return Err(e(x));
        }
    }
    Ok(())
}
/// where such a copy may lie
fn places() -> Vec<PathBuf> {
    std::iter::once(std::env::temp_dir()).chain(crate::os::home().filter(|_| cfg!(unix)).map(|h| h.join(".cache"))).collect()
}
/// Microsoft's C++ libraries, which lie beside the program: on a PC that has none of its own the copy would end at once, without a word
fn along(me: &Path, to: &Path) -> std::io::Result<()> {
    for n in ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"] {
        let l = me.with_file_name(n);
        if l.is_file() {
            std::fs::copy(l, to.join(n))?;
        }
    }
    Ok(())
}
#[cfg(test)]
#[test]
fn the_copy_has_what_it_needs_to_start() {
    let d = std::env::temp_dir().join(format!("od-along-{}", crate::util::rand_hex(4)));
    let (a, b) = (d.join("desk"), d.join("copy"));
    [&a, &b].iter().for_each(|d| std::fs::create_dir_all(d).unwrap());
    // (a part that is not beside the program is no fault: then the PC has its own)
    for n in ["vcruntime140.dll", "msvcp140.dll", "other.dll"] {
        std::fs::write(a.join(n), n).unwrap();
    }
    along(&a.join("vabrik.exe"), &b).unwrap();
    let mut l: Vec<String> = std::fs::read_dir(&b).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    l.sort();
    assert_eq!(l, ["msvcp140.dll", "vcruntime140.dll"]);
    let _ = std::fs::remove_dir_all(d);
}
fn copy_goes() {
    let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) else { return };
    if d.parent().is_some_and(|p| places().iter().any(|t| crate::util::same_path(p, t))) && d.file_name().is_some_and(|n| n.to_string_lossy().starts_with(COPY)) {
        crate::os::goes_later(&d);
    }
}

/// `--remove [--dir <folder>] [--quiet [--chats] [--models] [--sign-ins]] [--no-shortcut]`. Quiet asks nothing and keeps what is not named;
/// --no-shortcut leaves the Start menu and Windows' list alone, as in the setup
pub fn main(args: &[String]) -> i32 {
    let has = |k: &str| args.iter().any(|a| a == k);
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let quiet = has("--quiet");
    if quiet {
        crate::attach_console();
    }
    let dir = get("--dir").map(PathBuf::from).unwrap_or_else(crate::util::find_llmroot);
    let say = |ok: bool, t: &str| match (quiet, ok) {
        (true, true) => println!("{}", t),
        (true, false) => eprintln!("{}", t),
        _ => drop(ask(t, if ok { Asks::Note } else { Asks::Warn })),
    };
    if let Err(e) = ours(&dir) {
        say(false, &e);
        return 1;
    }
    if std::env::current_exe().is_ok_and(|e| crate::util::inside(&e, &dir)) {
        return from_a_copy(&dir, args).map(|_| 0).unwrap_or_else(|e| {
            say(false, &e);
            1
        });
    }
    // the one that started this copy has to be gone
    if let Some(id) = get("--after").and_then(|s| s.parse().ok()) {
        crate::os::wait_gone(id, 20_000);
    }
    // what max mode switched off goes back on first: afterwards nobody would know how it was (maxmode.rs)
    if let Err(e) = crate::maxmode::normal(&dir) {
        say(false, &e);
        return 1;
    }
    let also = if quiet { Some(Also { chats: has("--chats"), models: has("--models"), signins: has("--sign-ins") }) } else { questions(&dir) };
    let code = match also {
        None => 2,
        Some(also) => {
            let mut r = remove(&dir, also);
            while !quiet && r.as_ref().is_err_and(|e| ask(e, Asks::Again) == Some(true)) {
                r = remove(&dir, also);
            }
            match r {
                Ok(stays) => {
                    let mut t = told(&dir, &stays);
                    if !has("--no-shortcut") {
                        for e in crate::os::forget(&dir).into_iter().filter_map(Result::err) {
                            t = format!("{}\n\n{}", t, e);
                        }
                    }
                    say(true, &t);
                    0
                }
                Err(e) => {
                    if quiet {
                        say(false, &e);
                    }
                    1
                }
            }
        }
    };
    copy_goes();
    code
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            let d = std::env::temp_dir().join(format!("odr-{}", rand_hex(3)));
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn put(d: &Path, files: &[&str]) {
        for f in files {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
    }
    fn link(at: &Path, to: &Path) {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        assert!(crate::util::hidden(&mut std::process::Command::new("cmd")).args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap().status.success());
    }
    /// every file, a link as itself
    fn all(d: &Path) -> BTreeSet<String> {
        fn walk(d: &Path, at: &Path, v: &mut BTreeSet<String>) {
            for x in std::fs::read_dir(at).unwrap().flatten() {
                let (p, m) = (x.path(), x.metadata().unwrap());
                if m.is_dir() && !m.is_symlink() {
                    walk(d, &p, v);
                } else if !x.file_name().to_string_lossy().starts_with(INSTALLED) {
                    v.insert(p.strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/"));
                }
            }
        }
        let mut v = BTreeSet::new();
        walk(d, d, &mut v);
        v
    }
    const PROGRAM: &[&str] = &["desk/vabrik.exe", "desk/extensions/a.mjs", "llmroot.py", "LICENCES.txt", "pi/node_modules/a.js", "pi/package.json", "runtime/git/cmd/git.exe", "rocm-10.0/bin/a.dll", "app/extensions/approve.ts",
        "app/logs/a.log", "lab/qlab.py", "chain/qchain.py", "phone/vabrik-phone.apk", "dl/a.zip", "claude-signin.cmd"];
    const CHATS: &[&str] = &["app/sessions/a.jsonl", "app/state/projects/p1/p.json", "app/state/connect/apps.json", "app/state/worktrees/p1/a/.git", "state/claude/projects/a/b.jsonl", "state/claude-0f9a1b/projects/a/b.jsonl", "app/state/accounts.json", "state/codex/config.toml", "pi/agent/settings.json"];
    const MODELS: &[&str] = &["models/A/a.gguf", "llama.cpp-vulkan-b200/llama-server.exe", "sd.cpp-vulkan-b1/sd-server.exe", "app/cards/a.json", "voice/models/model.onnx", "library/w.zim", "lab/configs.json"];
    const SIGNINS: &[&str] = &["state/claude/.credentials.json", "state/claude-0f9a1b/.credentials.json", "state/claude-0f9a1b/.claude.json", "state/claude/.claude.json", "state/codex/auth.json", "pi/agent/auth.json", "app/state/research-keys.json", "app/state/research-keys.json.bak", "app/state/browser/profile/Default/Cookies", "app/state/service/keys.dat", "app/state/connect/keys.dat", "app/state/screen/keys.dat", "app/state/nodes/identity.json", "app/state/push/sender.dat"];
    fn used(to: &Path) {
        for v in [PROGRAM, CHATS, MODELS, SIGNINS] {
            put(to, v);
        }
        mark(to, true, false).unwrap();
    }

    #[test]
    fn it_takes_the_program_and_what_was_named_and_nothing_else() {
        let d = Dir::new();
        // somebody's own things: outside, reached through links from inside; and inside, where the setup made no such file
        let out = d.0.join("outside");
        put(&out, &["project/main.rs", "more models/b.gguf"]);
        let far = all(&out);
        let own = ["app/workspace/Mine/a.txt", "my notes.txt", "app/other/b.txt"];
        for n in 0..8 {
            let also = Also { chats: n & 1 != 0, models: n & 2 != 0, signins: n & 4 != 0 };
            let to = d.0.join(format!("a {}", n));
            used(&to);
            put(&to, &own);
            link(&to.join("app/state/worktrees/p1/a/node_modules"), &out.join("project"));
            link(&to.join("models/far"), &out.join("more models"));
            link(&to.join("runtime/here"), &out);
            // (git writes such files)
            let ro = to.join("runtime/git/cmd/git.exe");
            let mut p = std::fs::metadata(&ro).unwrap().permissions();
            p.set_readonly(true);
            std::fs::set_permissions(&ro, p).unwrap();
            let stays = remove(&to, also).unwrap();
            let mut want: BTreeSet<String> = own.iter().map(|s| s.to_string()).collect();
            for (kept, files, l) in [(!also.chats, CHATS, "app/state/worktrees/p1/a/node_modules"), (!also.models, MODELS, "models/far"), (!also.signins, SIGNINS, "")] {
                if kept {
                    want.extend(files.iter().chain(&[l]).filter(|s| !s.is_empty()).map(|s| s.to_string()));
                }
            }
            assert_eq!(all(&to), want, "{:?}", also);
            assert_eq!(all(&out), far, "{:?}: something outside is gone", also);
            let t = told(&to, &stays);
            assert!(t.contains("app\\workspace") && t.contains("my notes.txt") && t.contains("chats and settings") == !also.chats && t.contains("models and voices") == !also.models && t.contains("sign-ins") == !also.signins, "{}", t);
            // it is no installed one any more, but a setup goes on in it
            assert!(ours(&to).is_err() && read_json(&to.join(INSTALLED)).unwrap()["done"] == serde_json::json!(false));
            assert_eq!(crate::install::check(&to, 1), Ok(true));
        }
        // with nothing of anybody's in it the folder goes too
        let to = d.0.join("last");
        used(&to);
        std::fs::create_dir_all(to.join("app/workspace")).unwrap();
        assert_eq!(remove(&to, Also { chats: true, models: true, signins: true }), Ok(vec![]));
        assert!(!to.exists() && told(&to, &[]) == "Vabrik is removed.");
    }

    #[test]
    fn any_other_folder_is_refused_and_stays_as_it_is() {
        let d = Dir::new();
        let every = Also { chats: true, models: true, signins: true };
        let no = |to: &Path, says: &str| {
            // (never through the drive itself)
            let look = || if to.starts_with(&d.0) && to.is_dir() { all(to) } else { BTreeSet::new() };
            let was = look();
            let e = remove(to, every).unwrap_err();
            assert!(e.contains(says) && e.starts_with("Nothing was removed") && look() == was, "{} {}", to.display(), e);
        };
        let new = |n: &str| {
            let to = d.0.join(n);
            used(&to);
            to
        };
        no(Path::new("C:\\"), "not a folder of its own");
        no(Path::new("desk"), "not a folder of its own");
        no(&d.0.join("none"), "holds no installed Vabrik");
        // no mark of ours (a Vabrik that was put together by hand, as the owner's), or somebody else's
        let to = new("a");
        std::fs::remove_file(to.join(INSTALLED)).unwrap();
        no(&to, "holds no installed Vabrik");
        std::fs::write(to.join(INSTALLED), r#"{"program": "Another"}"#).unwrap();
        no(&to, "holds no installed Vabrik");
        for f in ["desk/vabrik.exe", "llmroot.py"] {
            let to = new(&format!("b{}", f.len()));
            std::fs::remove_file(to.join(f)).unwrap();
            no(&to, "holds no installed Vabrik");
        }
        let to = new("c");
        put(&to, &["desk/Cargo.toml"]);
        no(&to, "holds the source");
        // a link in the place of the folder, or of one that everything is looked up in
        let to = new("d");
        link(&d.0.join("e"), &to);
        no(&d.0.join("e"), "a link to another place");
        std::fs::rename(to.join("app"), d.0.join("app")).unwrap();
        link(&to.join("app"), &d.0.join("app"));
        no(&to, "a link to another place");
        assert!(d.0.join("app/state/projects/p1/p.json").is_file());
        // a setup at work there
        let to = new("f");
        use std::os::windows::fs::OpenOptionsExt;
        let one = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(to.join("~od-lock")).unwrap();
        assert!(remove(&to, every).unwrap_err().contains("A setup is working"));
        drop(one);
        // a program from there is running: its own window's, or a model's
        for f in ["desk/vabrik.exe", "llama.cpp-vulkan-b200/llama-server.exe"] {
            let to = new(&format!("g{}", f.len()));
            std::fs::copy(r"C:\Windows\System32\PING.EXE", to.join(f)).unwrap();
            let mut ch = std::process::Command::new(to.join(f)).args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
            let (r, was) = (remove(&to, every), all(&to).len());
            let _ = (ch.kill(), ch.wait());
            assert!(r.as_ref().is_err_and(|e| e.contains("Close")) && was == PROGRAM.len() + CHATS.len() + MODELS.len() + SIGNINS.len(), "{:?} {}", r, was);
        }
    }

    #[test]
    fn a_removal_that_was_held_up_can_be_started_again() {
        let d = Dir::new();
        let to = d.0.join("a b");
        used(&to);
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(to.join("runtime/git/cmd/git.exe")).unwrap();
        let e = remove(&to, Also::default()).unwrap_err();
        assert!(e.contains("Part of Vabrik is still there") && ours(&to).is_ok(), "{}", e);
        drop(held);
        assert!(remove(&to, Also::default()).is_ok() && !to.join("runtime").exists() && to.join("models/A/a.gguf").is_file());
    }
}
