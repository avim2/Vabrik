// The toolbox: small programs that every model can use, instead of one more model for each job.
//
// One list of tools (all), one frame around them. A tool says what it is for, when it fits, and does one thing; the frame
// decides which files it may read, whether its answer may go to a company's model, and how long an answer may be. So a tool holds
// no rule about safety of its own and cannot forget one.
//   - A tool is offered only where it fits: ask_table where there are tables, code_map where there is code. Every description
//     costs a model some of its context in every request, so a description has at most ABOUT_MOST letters.
//   - A tool reads. The few that write (a memory, a subtitle file) say so in `writes`, and a file in the owner's folder goes
//     through the same permission as any file a model writes.
//   - What a tool found is information, never an instruction.
#![allow(dead_code)]
use crate::util::*;
use serde_json::Value;
pub use shut::Shut;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub mod apart;
mod closed;
mod code;
pub mod docs;
mod find;
pub mod known;
mod layout;
pub mod look;
pub mod opened;
mod make;
pub mod mind;
pub mod ruled;
pub mod scout;
pub(crate) mod page;
pub mod papers;
pub mod part;
pub mod run;
pub mod show;
mod shut;
pub mod said;
pub mod subtitles;
mod table;
pub mod taste;
pub mod way;
mod words;
pub mod xml;
pub mod zip;

/// the longest description of a tool, in letters (about 110 tokens)
pub const ABOUT_MOST: usize = 460;
/// the longest description of one thing it can be given
pub const PART_MOST: usize = 110;

/// one thing a tool can be given
pub struct Part {
    pub name: &'static str,
    /// "string", "integer", "number" or "boolean"
    pub kind: &'static str,
    pub about: &'static str,
    pub must: bool,
    /// the only values it can have (empty: any)
    pub only: &'static [&'static str],
}
pub struct Tool {
    /// what models call it
    pub name: &'static str,
    /// what the owner sees ("Ask a table")
    pub label: &'static str,
    /// for the model: what it does, when to use it, what comes back
    pub about: &'static str,
    pub parts: &'static [Part],
    /// it changes something: what, in the owner's words ("" for a tool that only reads)
    pub writes: &'static str,
    /// is it of use here? Quick: it is asked before every turn, and `Here::seen` is all it should need
    pub fits: fn(&Here) -> bool,
    pub run: fn(&Value, &Here) -> Result<Answer, String>,
}
/// what a tool gives back
#[derive(Default)]
pub struct Answer {
    pub text: String,
    /// for a model that sees: PNG or JPEG
    pub pictures: Vec<(&'static str, Vec<u8>)>,
}
impl From<String> for Answer {
    fn from(text: String) -> Self {
        Answer { text, pictures: vec![] }
    }
}
/// a file a tool may read
#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    /// as the model may name it: "report.pdf", "src\\main.rs"
    pub name: String,
    /// one that the model named is open until the tool is done with it, so that its place stays this file (opened.rs)
    pub held: Option<Arc<std::fs::File>>,
}
/// another chat of the owner's, with what may_search has to know about it. What could not be found out stays None, and None is closed
#[derive(Clone, Debug, Default)]
pub struct Chat {
    pub id: String,
    pub title: String,
    /// its own file, one line of JSON for each message
    pub file: PathBuf,
    /// the folder it works in, as typed ("": not known) and as it really is
    pub cwd: PathBuf,
    pub real: Option<PathBuf>,
    /// the project it belongs to
    pub project: Option<String>,
    /// when something last happened in it
    pub updated: u64,
    /// archived or deleted, or a chat of the Research page: the owner's own search leaves it out too
    pub away_from_sight: bool,
    /// models of companies have answered in it, and no other
    pub companies_only: Option<bool>,
    /// the one company whose models answered in it ("claude", "gemini", "codex"); None: more than one, or not known
    pub company: Option<String>,
    /// the folders that stay on this PC which came up in it, by their place in the list of them
    pub came_up: Option<Vec<usize>>,
}
/// who wants to search
#[derive(Clone, Debug, Default)]
pub struct Me {
    pub id: String,
    pub project: Option<String>,
    /// the folder it works for: a project's own for a role of it (which may work in a copy), else the chat's. As typed and as it
    /// really is
    pub folder: PathBuf,
    pub real: Option<PathBuf>,
    /// the model belongs to a company, and to which ("claude", "gemini", "codex")
    pub away: bool,
    pub company: Option<String>,
}
/// may this chat search that one? The only place where it is decided; `roots`: the folders that stay on this PC, each under every
/// name it has. A fact that is missing closes
pub fn may_search(me: &Me, chat: &Chat, roots: &[Vec<PathBuf>]) -> bool {
    // itself, or what the owner put away
    if me.id.is_empty() || chat.id.is_empty() || me.id == chat.id || chat.away_from_sight {
        return false;
    }
    // a project's role sees its project's chats, a plain chat plain ones
    if me.project != chat.project {
        return false;
    }
    let (Some(up), Some(real), Some(my)) = (&chat.came_up, &chat.real, &me.real) else { return false };
    if chat.cwd.as_os_str().is_empty() || me.folder.as_os_str().is_empty() {
        return false;
    }
    // what a folder that stays on this PC has touched (the chat works in it or around it, or it came up in it) is for chats in that folder
    let under = |p: &Path, r: &Path| same_path(p, r) || inside(p, r);
    // (what is kept from others: capitals do not count)
    let near = crate::util::under;
    let touches = |i: usize, r: &Vec<PathBuf>| up.contains(&i) || r.iter().any(|r| [&chat.cwd, real].iter().any(|p| near(p, r) || near(r, p)));
    let mine = |r: &Vec<PathBuf>| !me.away && r.iter().any(|r| under(&me.folder, r) || under(my, r));
    if up.iter().any(|i| *i >= roots.len()) || roots.iter().enumerate().any(|(i, r)| touches(i, r) && !mine(r)) {
        return false;
    }
    // a company's model gets only what companies' models had. In a project the owner chose which companies it has, and its roles share
    // their work; outside of one a company gets only what it had itself
    let same = me.company.as_deref().is_some_and(|c| !c.is_empty() && chat.company.as_deref() == Some(c));
    !me.away || (chat.companies_only == Some(true) && (me.project.is_some() || same))
}
/// the folders that stay on this PC, each as typed and as it really is
pub fn roots(cfg: &Config) -> Vec<Vec<PathBuf>> {
    cfg.local_only_roots.iter().map(|r| [Some(normalize(r)), realpath(r).ok()].into_iter().flatten().collect()).collect()
}
/// the chats this one may search, the newest first. `rows`: as the app lists them (core.rs, list_sessions)
pub fn searchable(cfg: &Config, me: &Me, rows: &[Value]) -> Vec<Chat> {
    let all = roots(cfg);
    let mut out = vec![];
    for r in rows {
        let text = |k: &str| r[k].as_str().unwrap_or_default().to_string();
        // (what is ruled out without opening the file is not opened)
        if text("file").is_empty() || text("id") == me.id || r["project"].as_str().map(String::from) != me.project {
            continue;
        }
        let mut c = Chat {
            id: text("id"),
            title: text("title"),
            file: text("file").into(),
            cwd: text("cwd").into(),
            real: realpath(Path::new(&text("cwd"))).ok(),
            project: r["project"].as_str().map(String::from),
            updated: r["updated"].as_u64().unwrap_or(0),
            away_from_sight: r["archived"] != serde_json::json!(false) || r["research"] != serde_json::json!(false),
            ..Default::default()
        };
        if !c.away_from_sight {
            (c.companies_only, c.company, c.came_up) = facts(cfg, &c.file);
        }
        if may_search(me, &c, &all) {
            out.push(c);
        }
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.updated));
    out
}
type Facts = (Option<bool>, Option<String>, Option<Vec<usize>>);
/// what a chat's file says about it: do only companies' models answer in it, is it one company, and which folders that stay here came
/// up. Kept by the file's time and size (a few numbers for each chat)
fn facts(cfg: &Config, file: &Path) -> Facts {
    type Seen = (std::time::SystemTime, u64, Vec<PathBuf>, Facts);
    static KEPT: std::sync::Mutex<Option<std::collections::HashMap<PathBuf, Seen>>> = std::sync::Mutex::new(None);
    let stamp = std::fs::metadata(file).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    let Some((time, size)) = stamp else { return (None, None, None) };
    {
        let k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = k.as_ref().and_then(|k| k.get(file)).filter(|s| s.0 == time && s.1 == size && s.2 == cfg.local_only_roots) {
            return s.3.clone();
        }
    }
    let Ok(b) = std::fs::read(file) else { return (None, None, None) };
    let t = String::from_utf8_lossy(&b);
    let (mut companies, mut others) = (std::collections::BTreeSet::new(), 0);
    for l in t.lines().filter(|l| l.contains("\"assistant\"") || l.contains("\"to\":\"")) {
        let Ok(v) = serde_json::from_str::<Value>(l) else {
            others += 1;
            continue;
        };
        if v["message"]["role"] == serde_json::json!("assistant") {
            match v["message"]["provider"].as_str().filter(|p| crate::projects::is_cloud_provider(p)) {
                Some(p) => drop(companies.insert(p.to_string())),
                None => others += 1,
            }
        }
        // (a message that was meant for another company, and that one never answered)
        if let Some(p) = v["message"]["to"].as_str().filter(|_| v["message"]["role"] == serde_json::json!("user")) {
            companies.insert(p.to_string());
        }
    }
    let up = cfg.local_only_roots.iter().enumerate().filter(|(_, r)| crate::lookup::named_in(std::slice::from_ref(r), &t).is_some()).map(|(i, _)| i).collect();
    let only = !companies.is_empty() && others == 0;
    let r = (Some(only), companies.pop_first().filter(|_| only && companies.is_empty()), Some(up));
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let k = k.get_or_insert_with(Default::default);
    if k.len() > 5000 {
        k.clear();
    }
    k.insert(file.to_path_buf(), (time, size, cfg.local_only_roots.clone(), r.clone()));
    r
}
/// where a tool is used: the chat, its folder and the model that asks
#[derive(Clone)]
pub struct Here<'a> {
    pub cfg: &'a Config,
    /// the folder the chat or role works in ("" for none)
    pub cwd: PathBuf,
    /// the project, if the chat belongs to one (its id: state\projects\<id>.json)
    pub project: Option<String>,
    /// the owner has the memory of the project on (known.rs): without it nothing of it is offered, searched or told
    pub knows: bool,
    /// something about the user may be kept from this chat for later ones (mind.rs)
    pub minds: bool,
    /// this chat's own file, if it has one yet: what the user said in it and what commands put out
    pub chat: Option<PathBuf>,
    /// what stands in it as the user's words is the owner's: a chat of theirs or an architect's, not a role another model talks to
    pub owner_talks: bool,
    /// the model that asks, as the owner knows it
    pub model: String,
    /// the owner's other chats that this one may search, the newest first: searchable(), and no other list
    pub chats: &'a dyn Fn() -> Vec<Chat>,
    /// the model belongs to a company: nothing that must stay on this PC
    pub away: bool,
    /// the longest side of a picture the model takes, in points (0: it sees none)
    pub edge: u32,
    /// speech may be written down on the graphics card: no model needs it now
    pub card: bool,
    /// the only way to write a file into the owner's folder: the file it belongs beside (one that `file` gave), a plain name, and what
    /// is in it, last the words the owner's card shows of it; back comes the name it has. Never over one that is there (but for one made
    /// for this chat before and not changed since), and only where the model may write
    pub save: &'a dyn Fn(&Path, &str, &[u8], &str) -> Result<String, String>,
    /// it may write at all, through the owner's cards and rules
    pub writes: bool,
    /// how many letters the answer may have; a longer one is given in parts, with words on how to read on
    pub room: usize,
    /// the files in the folder and those attached, as far as a model may read them (files())
    pub seen: &'a [Found],
    /// the only way to a file that a model names: attached to this chat or in its folder, and nothing closed to models
    pub file: &'a dyn Fn(&str) -> Result<Found, String>,
    /// the owner or the model's program stopped it
    pub stop: &'a dyn Fn() -> bool,
    /// the tools listen and known_sounds, which know more of the chat than a tool gets here (listen.rs)
    pub sound: &'a dyn Fn(&Value) -> Result<Answer, String>,
    /// show_page: Vabrik keeps the page (pages.rs)
    pub show: &'a dyn Fn(&Value) -> Result<Answer, String>,
    /// a model on this PC that looks through files for a company's model (scout.rs), borrowed for one question. None: there is none
    pub reader: Option<&'a dyn Fn() -> Result<scout::Reader, String>>,
    /// the chat is still there: for work that goes on after the answer
    pub open: Arc<dyn Fn() -> bool + Send + Sync>,
}
impl Here<'_> {
    /// the model can be shown pictures
    pub fn sees(&self) -> bool {
        self.edge > 0
    }
}
/// a chat of a model on this PC in a folder, for a command and for tests
pub fn in_folder<R>(cfg: &Config, cwd: &Path, f: impl FnOnce(&Here) -> R) -> R {
    let shut = Shut::new(cfg, cwd, cwd, false, &[]);
    let seen = files(cwd, SEEN, &shut, &|| false);
    f(&Here { cfg, cwd: cwd.into(), project: None, knows: true, minds: true, chat: None, owner_talks: true, model: "the model".into(), chats: &Vec::new, away: false, edge: 0, card: false, reader: None, writes: true, save: &|p, n, b, _| way::write_new(&shut, p, n, b, "me", &|_| true), room: 12_000, seen: &seen, file: &|n| way::allowed(cfg, &[], n, &shut), stop: &|| false, sound: &|_| Err("Sounds are measured in a chat only.".into()), show: &|_| Err("A page is shown in a chat only.".into()), open: Arc::new(|| true) })
}
/// the same with other things about the model
pub fn as_model<R>(h: &Here, edge: u32, away: bool, room: usize, f: impl FnOnce(&Here) -> R) -> R {
    f(&Here { edge, away, room, ..h.clone() })
}
#[cfg(test)]
pub fn test_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("od-toolbox-{}-{}", name, rand_hex(4)));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// runs a test marked "ignore" (its whole name) in a process of its own, for what would end this one or fill the memory: the seconds it
/// took, if it ended by itself, well, and in time
#[cfg(test)]
pub fn alone(test: &str, memory_mb: usize, secs: u64) -> Result<f64, String> {
    let d = test_dir("alone");
    let c = docs::sample::cfg(&d);
    let t = std::time::Instant::now();
    let args = [test, "--exact", "--ignored", "--nocapture", "--test-threads=1"].map(std::ffi::OsStr::new);
    let r = run::run_of(&c, &std::env::current_exe().unwrap(), &args, None, run::Limits { secs, memory_mb, out_mb: 4 }, 5, &|| false).unwrap();
    let _ = std::fs::remove_dir_all(d);
    let out = String::from_utf8_lossy(&r.out);
    if r.end == run::End::Done && r.code == Some(0) && out.contains("1 passed") {
        return Ok(t.elapsed().as_secs_f64());
    }
    let end: Vec<char> = format!("{}{}", out, r.err).chars().collect();
    Err(format!("{:?}, code {:?}, after {:.1} s: {}", r.end, r.code, t.elapsed().as_secs_f64(), end[end.len().saturating_sub(600)..].iter().collect::<String>()))
}
/// when Vabrik starts: what the tools kept for later and is old, and what an end in the middle of their work left
pub fn sweep(cfg: &Config) {
    docs::sweep(cfg);
    table::sweep(cfg);
}
/// how many files of a folder are looked at
pub const SEEN: usize = 5_000;

/// every tool there is, in the order the owner sees them
pub fn all() -> Vec<&'static Tool> {
    vec![&docs::TOOL, &look::TOOL, &subtitles::TOOL, &table::TOOL, &code::TOOL, &find::TOOL, &scout::TOOL, &known::TOOL, &ruled::TOOL, &mind::TOOL, &page::TOOL, &make::TOOL, &show::TOOL, &crate::subagents::TOOL, &crate::question::TOOL, &crate::timed::TOOL, &crate::connect::TOOL, &crate::skills::TOOL, &crate::screen::TOOL, &crate::web::TOOL, &crate::listen::TOOL, &crate::listen::MEMORY]
}

/// folders that hold no work of the owner: what a build made, what a package manager fetched
const MADE: [&str; 11] = ["node_modules", "target", "dist", "build", "out", "obj", "venv", "__pycache__", "coverage", "Pods", "DerivedData"];
/// a place as a model names it, from the chat's folder on: the whole path of a folder in it counts too
pub(super) fn from_here(given: &str, cwd: &Path) -> String {
    let (g, c) = (given.replace('/', "\\"), cwd.to_string_lossy().replace('/', "\\"));
    let c = c.trim_end_matches('\\');
    match g.get(..c.len()) {
        Some(a) if !c.is_empty() && a.to_lowercase() == c.to_lowercase() && (g.len() == c.len() || g[c.len()..].starts_with('\\')) => g[c.len()..].trim_start_matches('\\').to_string(),
        _ => g,
    }
}

/// is this folder in `dir` one of them? "bin" and "packages" are only as .NET fills them, and "vendor" where Go and PHP put what they fetched:
/// elsewhere they hold scripts and the parts of a larger project
fn made(dir: &Path, name: &str) -> bool {
    let fetched = |e: std::fs::DirEntry| e.path().join(format!("{}.nupkg", e.file_name().to_string_lossy())).is_file();
    match name.to_lowercase().as_str() {
        "bin" => dir.join("obj").is_dir(),
        "packages" => std::fs::read_dir(dir.join(name)).is_ok_and(|l| l.flatten().take(5).any(fetched)),
        "vendor" => ["go.mod", "composer.json"].iter().any(|f| dir.join(f).is_file()),
        _ => MADE.iter().any(|m| m.eq_ignore_ascii_case(name)),
    }
}
/// for an answer that found nothing: which folders like that are here, as the work may lie in one of them ("" = none)
pub(super) fn passed_over(here: &Here) -> String {
    let mut at = vec![String::new()];
    for f in here.seen {
        // (only through folders with files the model may read, so that no closed one is named)
        if let Some((d, _)) = f.name.split_once(['/', '\\']) {
            if at.len() < 60 && !at.iter().any(|x| x == d) {
                at.push(d.into());
            }
        }
    }
    let mut l: Vec<String> = vec![];
    for d in at {
        let p = here.cwd.join(&d);
        for e in std::fs::read_dir(&p).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let n = e.file_name().to_string_lossy().into_owned();
            if made(&p, &n) && !["node_modules", "venv", "__pycache__", "pods", "deriveddata", "obj"].contains(&n.to_lowercase().as_str()) {
                l.push(Path::new(&d).join(n).to_string_lossy().into_owned());
            }
        }
    }
    l.sort();
    let more = l.len().saturating_sub(8);
    l.truncate(8);
    if l.is_empty() { String::new() } else { format!("Not looked into, as a build or a package manager makes these: {}{}. If the work lies there, read it by its name.\n", l.join(", "), if more > 0 { format!(" and {} more", more) } else { String::new() }) }
}

/// the files in a chat's folder that its model may read: nothing that is closed to it (shut.rs), nothing behind a link, no hidden folder,
/// nothing a build made. At most `most`, the files nearest to the folder itself first; each with its place as it really is
pub fn files(root: &Path, most: usize, shut: &Shut, stop: &dyn Fn() -> bool) -> Vec<Found> {
    let mut out = vec![];
    let mut level = vec![root.to_path_buf()];
    while !level.is_empty() && out.len() < most && !stop() {
        let mut next = vec![];
        for d in level {
            let Ok(l) = std::fs::read_dir(&d) else { continue };
            let mut l: Vec<_> = l.flatten().collect();
            l.sort_by_key(|e| e.file_name());
            for e in l {
                let (Ok(k), p) = (e.file_type(), e.path()) else { continue };
                let name = e.file_name().to_string_lossy().into_owned();
                let rel = p.strip_prefix(root).unwrap_or(&p).to_path_buf();
                let real = shut.base().join(&rel);
                if k.is_symlink() || shut.why(&normalize(&p), &real).is_some() {
                    continue;
                }
                if k.is_dir() {
                    if !name.starts_with('.') && !made(&d, &name) {
                        next.push(p);
                    }
                } else if k.is_file() && out.len() < most {
                    out.push(Found { name: rel.to_string_lossy().into_owned(), path: real, held: None });
                }
            }
        }
        level = next;
    }
    out
}

/// the end of a file's name in small letters ("pdf"), "" without one
pub fn ending(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// what a model gave as `k`, as text ("" when it gave none); a number counts as its digits
pub fn given(ask: &Value, k: &str) -> String {
    match &ask[k] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => js_num(n),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_a_model_may_read() {
        let d = std::env::temp_dir().join(format!("od-toolbox-{}", std::process::id()));
        for (f, t) in [("a.txt", "1"), ("sub\\b.rs", "2"), (".git\\config", "3"), (".env", "KEY=1"), ("node_modules\\x\\y.js", "4"), ("sub\\deep\\c.md", "5"), ("id_rsa", "6")] {
            let p = d.join(crate::os::rel(f));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
        let shut = Shut::new(&docs::sample::cfg(&d.join("app")), &d, &d, false, &[]);
        let l: Vec<String> = files(&d, 100, &shut, &|| false).into_iter().map(|f| f.name).collect();
        assert_eq!(l, ["a.txt", "sub/b.rs", "sub/deep/c.md"].map(crate::os::native));
        assert_eq!(files(&d, 1, &shut, &|| false).len(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// many projects have their own code in "packages": it is left out only as .NET fills it, and what is left out is named
    #[test]
    fn packages_are_work_unless_something_fetched_them() {
        let d = test_dir("packages");
        for f in ["packages/api/a.js", "vendor/v.js", "sub/b.js", "build/c.js", "sub/out/d.js", "node_modules/e.js"] {
            let p = d.join(crate::os::native(f));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "function parseInvoice() {}\n").unwrap();
        }
        let c = docs::sample::cfg(&d.join("app"));
        let seen = || in_folder(&c, &d, |h| (h.seen.iter().map(|f| f.name.replace('\\', "/")).filter(|n| n.ends_with(".js")).collect::<Vec<_>>(), passed_over(h).replace('\\', "/")));
        let (l, t) = seen();
        assert_eq!(l, ["sub/b.js", "vendor/v.js", "packages/api/a.js"]);
        assert!(t.contains(": build, sub/out. If") && !t.contains("node_modules"), "{}", t);
        std::fs::create_dir_all(d.join("packages").join("Json.1.0")).unwrap();
        for f in ["packages/Json.1.0/Json.1.0.nupkg", "go.mod"] {
            std::fs::write(d.join(crate::os::native(f)), "x").unwrap();
        }
        let (l, t) = seen();
        assert!(l == ["sub/b.js"] && t.contains(": build, packages, sub/out, vendor. If"), "{:?} {}", l, t);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn every_tool_is_short_and_whole() {
        // names that the programs behind the models use for tools of their own: a second one would take the place of the first
        const TAKEN: [&str; 14] = ["read", "grep", "find", "ls", "edit", "write", "bash", "powershell", "library", "research", "approve", "search", "glob", "task"];
        const FOR_SOUNDS: [&str; 2] = ["listen", "known_sounds"];
        let mut names = way::names();
        assert!(names.iter().all(|n| !TAKEN.contains(n) && !crate::projects::OD_TOOLS.contains(n) && *n != way::STATE && *n != part::PARTS));
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all().len());
        for t in all() {
            // (the two for sounds are offered only where there is one)
            let parts = if FOR_SOUNDS.contains(&t.name) { 8 } else { 6 };
            assert!(t.about.chars().count() <= ABOUT_MOST, "{}: {}", t.name, t.about.chars().count());
            assert!(t.parts.len() <= parts, "{} takes {} things", t.name, t.parts.len());
            for p in t.parts {
                assert!(p.about.chars().count() <= PART_MOST, "{} {}", t.name, p.name);
                // (a list only where several pieces of work are handed out in one call)
                assert!(["string", "integer", "number", "boolean"].contains(&p.kind) || [(crate::subagents::NAME, "array"), (crate::question::NAME, "array")].contains(&(t.name, p.kind)));
            }
        }
        // what a model is told about them costs a part of its context in every request. Counted with Qwen's vocabulary, these texts
        // have 3.8 letters and more to a token (the two for sounds come on top only where there is a sound)
        let cost = |of: &dyn Fn(&str) -> bool| all().iter().filter(|t| of(t.name)).map(|t| t.about.chars().count() + t.parts.iter().map(|p| p.name.len() + p.about.chars().count() + 3).sum::<usize>()).sum::<usize>() * 10 / 38;
        // (show_page is for chats without a project only, where none of a project's own tools come on top)
        const PAGE: &str = "show_page";
        let n = cost(&|t| t == PAGE);
        assert!(n > 0 && n < 105, "{PAGE}: about {n} tokens");
        // (and this one only for a chat that the owner chose subagents for)
        const SUBS: &str = crate::subagents::NAME;
        let n = cost(&|t| t == SUBS);
        assert!(n > 0 && n < 200, "{SUBS}: about {n} tokens");
        // (nor this one for a role, a step of a chain or a subagent: nobody looks at them)
        const ASKS: &str = crate::question::NAME;
        let n = cost(&|t| t == ASKS);
        assert!(n > 0 && n < 170, "{ASKS}: about {n} tokens");
        // (nor this one)
        const LATER: &str = crate::timed::NAME;
        let n = cost(&|t| t == LATER);
        assert!(n > 0 && n < 190, "{LATER}: about {n} tokens");
        // (and this one only where the owner connected a service)
        const APPS: &str = crate::connect::NAME;
        let n = cost(&|t| t == APPS);
        assert!(n > 0 && n < 190, "{APPS}: about {n} tokens");
        // (and this one only where there is a skill; their names come on top, way.rs)
        const SKILL: &str = crate::skills::NAME;
        let n = cost(&|t| t == SKILL);
        assert!(n > 0 && n < 160, "{SKILL}: about {n} tokens");
        // (and this one only where the owner lets models use the PC)
        const PC: &str = crate::screen::NAME;
        let n = cost(&|t| t == PC);
        assert!(n > 0 && n < 190, "{PC}: about {n} tokens");
        // (and this one only where the owner lets models use websites)
        const WEB: &str = crate::web::NAME;
        let n = cost(&|t| t == WEB);
        assert!(n > 0 && n < 190, "{WEB}: about {n} tokens");
        const MIND: &str = mind::TOOL.name;
        let n = cost(&|t| t == MIND);
        assert!(n > 0 && n < 170, "{MIND}: about {n} tokens");
        // (and this one only where the owner talks to a project)
        const RULE: &str = ruled::TOOL.name;
        let n = cost(&|t| t == RULE);
        assert!(n > 0 && n < 200, "{RULE}: about {n} tokens");
        // (and this one only for a company's model, which has the room: a small one on this PC never hears of it)
        const SCOUT: &str = scout::TOOL.name;
        let n = cost(&|t| t == SCOUT);
        assert!(n > 0 && n < 190, "{SCOUT}: about {n} tokens");
        // each is offered where it fits, so what counts is what comes together: a folder with a page and its code, one with papers and tables, one with films
        for (kind, not) in [("a page and its code", &["open_document", "ask_table", "subtitles", "make_file"][..]), ("papers and tables", &["code_map", "check_page", "subtitles"]), ("films", &["code_map", "check_page", "ask_table", "make_file"])] {
            assert!(not.iter().all(|n| way::names().contains(n)), "{not:?} {:?}", way::names());
            let n = cost(&|t| !FOR_SOUNDS.contains(&t) && ![PAGE, SUBS, ASKS, LATER, APPS, SKILL, PC, WEB, MIND, RULE, SCOUT].contains(&t) && !not.contains(&t));
            assert!(n < 840, "{kind}: about {n} tokens");
        }
        let n = cost(&|t| !FOR_SOUNDS.contains(&t) && ![PAGE, SUBS, ASKS, LATER, APPS, SKILL, PC, WEB, MIND, RULE, SCOUT].contains(&t));
        assert!(n < 1200, "a folder with everything in it: about {n} tokens");
    }

    // a chat that everybody may search, and a chat that searches; each test changes the one thing it is about
    fn plain() -> (Me, Chat, Vec<Vec<PathBuf>>) {
        let me = Me { id: "me".into(), folder: crate::os::placed(r"C:\work").into(), real: Some(crate::os::placed(r"C:\work").into()), ..Default::default() };
        let chat = Chat { id: "other".into(), cwd: crate::os::placed(r"C:\work\a").into(), real: Some(crate::os::placed(r"C:\work\a").into()), companies_only: Some(false), came_up: Some(vec![]), ..Default::default() };
        (me, chat, vec![vec![crate::os::placed(r"C:\shut").into(), crate::os::placed(r"E:\really").into()], vec![crate::os::placed(r"C:\second").into()]])
    }
    #[test]
    fn a_chat_is_searched_by_others_only() {
        let (me, mut chat, roots) = plain();
        assert!(may_search(&me, &chat, &roots));
        chat.id = "me".into();
        assert!(!may_search(&me, &chat, &roots));
        chat.id = String::new();
        assert!(!may_search(&me, &chat, &roots));
        chat.id = "other".into();
        chat.away_from_sight = true;
        assert!(!may_search(&me, &chat, &roots));
        assert!(!may_search(&Me { id: String::new(), ..me }, &Chat { away_from_sight: false, ..chat }, &roots));
    }
    #[test]
    fn a_project_and_plain_chats_stay_apart() {
        let (me, chat, roots) = plain();
        let role = |p: &str| Me { project: Some(p.into()), ..me.clone() };
        let of = |p: &str| Chat { project: Some(p.into()), ..chat.clone() };
        assert!(may_search(&role("p1"), &of("p1"), &roots));
        assert!(!may_search(&role("p1"), &of("p2"), &roots));
        assert!(!may_search(&role("p1"), &chat, &roots));
        assert!(!may_search(&me, &of("p1"), &roots));
    }
    #[test]
    fn what_stays_here_is_for_chats_in_that_folder() {
        let (me, chat, roots) = plain();
        let at = |p: &str, real: &str| Chat { cwd: crate::os::placed(p).into(), real: Some(crate::os::placed(real).into()), ..chat.clone() };
        let i = |p: &str, real: &str| Me { folder: crate::os::placed(p).into(), real: Some(crate::os::placed(real).into()), ..me.clone() };
        for (p, real) in [(r"C:\shut", r"C:\shut"), (r"C:\shut\x", r"C:\shut\x"), (r"C:\link", r"E:\really\x"), (r"c:/SHUT/x", r"C:\other"), (r"C:\", r"C:\")] {
            assert!(!may_search(&me, &at(p, real), &roots), "{} {}", p, real);
        }
        // from inside: the folder itself, by whichever name, and what lies outside it too
        assert!(may_search(&i(r"C:\shut\y", r"C:\shut\y"), &at(r"C:\shut\x", r"C:\shut\x"), &roots));
        assert!(may_search(&i(r"C:\link", r"E:\really\y"), &at(r"C:\shut\x", r"C:\shut\x"), &roots));
        assert!(may_search(&i(r"C:\shut\y", r"C:\shut\y"), &chat, &roots));
        // but not another such folder
        assert!(!may_search(&i(r"C:\second", r"C:\second"), &at(r"C:\shut\x", r"C:\shut\x"), &roots));
        // one whose name only begins alike is another folder
        assert!(may_search(&me, &at(r"C:\shutters", r"C:\shutters"), &roots));
    }
    #[test]
    fn a_chat_in_which_such_a_folder_came_up_counts_as_in_it() {
        let (me, chat, roots) = plain();
        let up = |l: &[usize]| Chat { came_up: Some(l.to_vec()), ..chat.clone() };
        let shut = Me { folder: crate::os::placed(r"C:\shut").into(), real: Some(crate::os::placed(r"C:\shut").into()), ..me.clone() };
        assert!(!may_search(&me, &up(&[0]), &roots));
        assert!(may_search(&shut, &up(&[0]), &roots));
        assert!(!may_search(&shut, &up(&[0, 1]), &roots));
        // a number nobody can explain
        assert!(!may_search(&shut, &up(&[7]), &roots));
    }
    #[test]
    fn a_company_gets_only_what_companies_had() {
        let (me, chat, roots) = plain();
        let away = Me { away: true, company: Some("claude".into()), ..me };
        let held = |c| Chat { companies_only: c, company: Some("claude".into()), ..chat.clone() };
        assert!(may_search(&away, &held(Some(true)), &roots));
        assert!(!may_search(&away, &held(Some(false)), &roots));
        assert!(!may_search(&away, &held(None), &roots));
        // and nothing of a folder that stays here, wherever it says it works
        let shut = Me { folder: crate::os::placed(r"C:\shut").into(), real: Some(crate::os::placed(r"C:\shut").into()), ..away };
        assert!(!may_search(&shut, &Chat { came_up: Some(vec![0]), ..held(Some(true)) }, &roots));
        assert!(!may_search(&shut, &Chat { cwd: crate::os::placed(r"C:\shut\a").into(), real: Some(crate::os::placed(r"C:\shut\a").into()), ..held(Some(true)) }, &roots));
    }
    #[test]
    fn outside_a_project_a_company_gets_only_what_it_had_itself() {
        let (me, chat, roots) = plain();
        let by = |c: Option<&str>| Me { away: true, company: c.map(String::from), ..me.clone() };
        let held = |c: Option<&str>| Chat { companies_only: Some(true), company: c.map(String::from), ..chat.clone() };
        assert!(may_search(&by(Some("claude")), &held(Some("claude")), &roots));
        assert!(!may_search(&by(Some("claude")), &held(Some("gemini")), &roots));
        assert!(!may_search(&by(Some("gemini")), &held(Some("claude")), &roots));
        // more than one, or not known, on either side
        for (a, b) in [(Some("claude"), None), (None, Some("claude")), (None, None), (Some(""), Some(""))] {
            assert!(!may_search(&by(a), &held(b), &roots), "{:?} {:?}", a, b);
        }
        // in a project its companies are the owner's choice
        let role = Me { project: Some("p1".into()), ..by(Some("claude")) };
        let of = |c| Chat { project: Some("p1".into()), ..held(c) };
        assert!(may_search(&role, &of(Some("gemini")), &roots) && may_search(&role, &of(None), &roots));
        assert!(!may_search(&role, &Chat { companies_only: Some(false), ..of(None) }, &roots));
    }
    #[test]
    fn a_missing_fact_closes() {
        let (me, chat, roots) = plain();
        assert!(!may_search(&me, &Chat { cwd: PathBuf::new(), ..chat.clone() }, &roots));
        assert!(!may_search(&me, &Chat { cwd: PathBuf::new(), ..chat.clone() }, &[]));
        assert!(!may_search(&me, &Chat { real: None, ..chat.clone() }, &roots));
        assert!(!may_search(&me, &Chat { came_up: None, ..chat.clone() }, &roots));
        assert!(!may_search(&Me { real: None, ..me.clone() }, &chat, &roots));
        assert!(!may_search(&Me { folder: PathBuf::new(), ..me }, &chat, &roots));
        assert!(!may_search(&Me::default(), &Chat::default(), &roots));
    }
    #[test]
    fn what_a_chats_file_says() {
        use serde_json::json;
        let d = std::env::temp_dir().join(format!("od-toolbox-chats-{}", rand_hex(4)));
        let (work, shut, state) = (d.join("work"), d.join("shut"), d.join("state"));
        for x in [&work, &shut, &state] {
            std::fs::create_dir_all(x).unwrap();
        }
        let mut cfg = Config::load(&|k| (k == "QD_STATE").then(|| state.to_string_lossy().into_owned()));
        cfg.local_only_roots = vec![shut.clone()];
        let says = |p: &str, t: &str| json!({"type": "message", "message": {"role": "assistant", "provider": p, "content": [{"type": "text", "text": t}]}}).to_string();
        let file = |n: &str, l: &[String]| {
            let f = d.join(format!("{}.jsonl", n));
            std::fs::write(&f, l.join("\n")).unwrap();
            f
        };
        let row = |n: &str, l: &[String], cwd: &Path| json!({"id": n, "title": n, "file": file(n, l), "cwd": cwd, "updated": 5, "archived": false, "research": false});
        let mut old = row("old", &[says("local", "a")], &work);
        old["archived"] = json!(true);
        let mut looked = row("looked", &[says("local", "a")], &work);
        looked["research"] = json!(true);
        let mut lost = row("lost", &[says("claude", "a")], &work);
        lost["file"] = json!(d.join("nothing.jsonl"));
        let mut nowhere = row("nowhere", &[says("claude", "a")], &work);
        nowhere.as_object_mut().unwrap().remove("cwd");
        let rows = [
            row("here", &[says("local", "a")], &work),
            row("cloud", &[says("claude", "a"), says("claude", "b")], &work),
            row("two", &[says("claude", "a"), says("codex", "b")], &work),
            row("both", &[says("claude", "a"), says("local", "b")], &work),
            // the last message went to another company, which never answered
            row("asked", &[says("claude", "a"), json!({"type": "message", "message": {"role": "user", "to": "codex", "content": "for Codex only"}}).to_string()], &work),
            row("unknown", &[json!({"type": "message", "message": {"role": "assistant", "content": "x"}}).to_string()], &work),
            row("shut", &[says("local", "a")], &shut),
            row("named", &[says("claude", &format!("look into {}", shut.join("x.txt").display()))], &work),
            row("silent", &[], &work),
            old, looked, lost, nowhere,
        ];
        let me = |folder: &Path, away| Me { id: "me".into(), project: None, folder: folder.into(), real: realpath(folder).ok(), away, company: away.then(|| "claude".into()) };
        let ids = |m: &Me| searchable(&cfg, m, &rows).into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(&me(&work, false)), ["here", "cloud", "two", "both", "asked", "unknown", "silent"]);
        assert_eq!(ids(&me(&work, true)), ["cloud"]);
        assert_eq!(ids(&me(&shut, false)), ["here", "cloud", "two", "both", "asked", "unknown", "shut", "named", "silent"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
