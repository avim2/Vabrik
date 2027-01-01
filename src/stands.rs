// Where each command of a line stands, once the `cd` before it is done. `cd build/shots && python sheet.py ../../all.png` writes into the
// folder the line began in, not two folders above it: read from there, that place is another one, and in a role's copy it was Vabrik's
// own folder (the owner's cards of 29 Dec 2026: eleven questions about nothing).
// It only narrows where that is sure. Wherever a `cd` may not have run, or leads to a place that cannot be told, a command is read from
// every folder it may stand in, the one the line began in always among them: a question too many, never one too few.
// Sure is only a plain `cd <place>`, to a folder that is there, that nothing before it can have kept from running or taken away, outside
// of loops, pipes, comments and what one of the shells would read in another way.
use crate::freedom::{below, called, carried, commands_as, place, One};
use crate::rules::prog;
use crate::util::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// programs that only look (`find`, `sed`, `sort` and `uniq` can change something: their words say so)
const LOOKS: [&str; 52] = [
    "ls", "dir", "cat", "type", "head", "tail", "less", "more", "grep", "rg", "findstr", "wc", "stat", "file", "tree", "du", "diff", "cmp", "sha256sum", "md5sum", "sort", "uniq", "cut", "nl", "echo", "cd", "pwd", "test",
    "which", "where", "get-content", "gc", "get-childitem", "gci", "select-string", "get-item", "get-filehash", "test-path", "[", "true", "false", "exit", "sleep", "date", "basename", "dirname", "realpath", "readlink", "cygpath",
    "tasklist", "get-process", "get-date",
];
/// ... and what changes something, but takes no folder away and moves none
const KEEPS: [&str; 10] = ["mkdir", "touch", "set", "export", "unset", "printf", "cp", "tee", "curl", "pushd"];
/// words with which a part of a line begins that may run or not, once or many times, and whose end cannot be told from here
const MAYBE: [&str; 9] = ["foreach", "case", "switch", "try", "catch", "function", "trap", "eval", "alias"];
/// after these nobody knows any more where a `cd` leads
const LOSES: [&str; 9] = ["popd", "pop-location", "eval", "set-alias", "new-alias", "sal", "nal", "shopt", "enable"];
const GOES: [&str; 6] = ["cd", "chdir", "set-location", "sl", "pushd", "push-location"];

/// one command of a line: the folders it may stand in, whether it only looks, and whether nothing it names can be changed by the line
pub(crate) struct Laid {
    pub c: One,
    pub at: Vec<PathBuf>,
    pub looks: bool,
    pub idle: bool,
}

/// `2>&1` is read as two: what stands behind the & is no command
fn rest_of(before: Option<&One>, c: &One) -> bool {
    before.is_some_and(|b| b.raw.last().is_some_and(|w| w.ends_with('>'))) && c.raw.len() == 1 && (c.raw[0] == "-" || c.raw[0].chars().all(|x| x.is_ascii_digit()))
}
/// nothing of it goes into a file (2>&1 and /dev/null are none)
fn nowhere(c: &One) -> bool {
    !c.low.iter().enumerate().any(|(i, w)| w.contains('>') && !w.contains("&1") && !w.ends_with("/dev/null") && !(matches!(w.as_str(), "2>" | "1>" | ">") && c.low.len() == i + 1) && c.low.get(i + 1).is_none_or(|n| n != "/dev/null" && n != "$null"))
}
fn looks(c: &One) -> bool {
    // (behind a closing bracket, and behind &>, stands only where it goes)
    if c.how.note == Some(0) || (c.low[0].contains('>') && (c.how.join == 't' || (c.how.join == 'r' && c.low.len() == 1))) {
        return c.how.note == Some(0) || nowhere(c);
    }
    let Some((p, rest)) = called(&c.low) else { return true };
    let out = || rest.iter().any(|w| w.starts_with("-o") || w.starts_with("--output"));
    let only = match p {
        "find" => !rest.iter().any(|w| matches!(w.as_str(), "-delete" | "-exec" | "-execdir" | "-ok" | "-okdir" | "-fprint" | "-fprint0" | "-fprintf" | "-fls")),
        "sed" => !rest.iter().any(|w| w.starts_with("-i") || w.starts_with("--in-place")),
        "sort" | "tree" | "less" | "diff" => !out(),
        "uniq" => rest.iter().filter(|w| !w.starts_with('-')).count() < 2,
        _ => LOOKS.contains(&p),
    };
    only && nowhere(c)
}
fn add(to: &mut Vec<PathBuf>, l: &[PathBuf]) {
    for p in l {
        if !to.contains(p) {
            to.push(p.clone());
        }
    }
}
/// it leaves the folders where they are
fn keeps(p: &str, rest: &[String], looks: bool) -> bool {
    let first = rest.first().map(String::as_str).unwrap_or("");
    match p {
        "find" => looks,
        "git" => ["add", "commit", "status", "diff", "log", "show", "rev-parse", "fetch", "push"].contains(&first),
        "npm" => ["install", "ci", "i"].contains(&first),
        "pip" => first == "install",
        _ => p.is_empty() || looks || LOOKS.contains(&p) || KEEPS.contains(&p),
    }
}
/// how many blocks a command opens or ends (`if`, `for` ... `fi`, `done`), and whether it begins one whose end cannot be told
fn turns(c: &One) -> (i32, bool) {
    let mut n = 0;
    for w in &c.low {
        match prog(w) {
            "then" | "else" | "elif" | "do" | "!" | "time" => {}
            "if" | "while" | "until" => n += 1,
            "for" | "select" => return (n + 1, false),
            "fi" | "done" => return (n - 1, false),
            p => return (n, MAYBE.contains(&p)),
        }
    }
    (n, false)
}
/// what stands behind a `cd`: the place, whether it says nothing but that, whether something is opened with it (that can fail), and
/// whether it has a word that cannot be told
struct Aim {
    to: Option<String>,
    plain: bool,
    opens: bool,
    odd: bool,
}
fn aim(words: &[String], pwd: bool) -> Aim {
    let mut a = Aim { to: None, plain: true, opens: false, odd: false };
    let mut l: Vec<&String> = vec![];
    let mut it = words.iter();
    while let Some(w) = it.next() {
        if w.contains('>') {
            a.opens = true;
            if w.ends_with('>') {
                it.next();
            }
        } else if w == "--" && l.is_empty() {
        } else if words.len() > 1 && (w.starts_with('-') || (cfg!(windows) && w.starts_with('/') && w.len() == 2)) {
            a.plain = false;
            a.odd |= !matches!(w.to_lowercase().as_str(), "/d" | "-path" | "-literalpath" | "-l" | "-p" | "-e");
        } else {
            l.push(w);
        }
    }
    if l.is_empty() && !a.opens && !words.iter().any(|w| w.starts_with('-')) {
        (a.plain, a.to) = (false, crate::os::home().map(|h| h.to_string_lossy().replace('\\', "/")));
        return a;
    }
    let [w] = l[..] else { return a };
    // (the person's own folder: in quotes one shell takes the ~ as it stands)
    let own = w.strip_prefix('~').filter(|r| r.is_empty() || r.starts_with(['/', '\\'])).and_then(|r| crate::os::home().map(|h| h.join(r.trim_start_matches(['/', '\\'])).to_string_lossy().replace('\\', "/")));
    if let Some(p) = own {
        (a.plain, a.to) = (false, Some(p));
        return a;
    }
    // ("$PWD/a" is a)
    let w = ["$PWD/", "${PWD}/", "$(pwd)/"].iter().find_map(|h| w.strip_prefix(h).filter(|_| pwd)).map(|r| format!("./{}", r)).unwrap_or(w.clone());
    if !(w.is_empty() || w.starts_with('-') || w.contains(['$', '%', '*', '?', '[', '`', '~'])) {
        // (`cd a\b` is ab for one shell and a\b for the others)
        a.plain &= !w.contains('\\');
        // (Windows drops a blank or a dot at the end of a name, and a shell may not)
        a.plain &= !w.split('/').any(|s| s.ends_with(' ') || (s.ends_with('.') && s != "." && s != ".."));
        a.to = Some(w);
    }
    a
}
/// where a `cd` leads from each of these folders; None: that cannot be told
fn led(w: &str, from: &[PathBuf]) -> Option<Vec<(PathBuf, PathBuf)>> {
    let mut out = vec![];
    for d in from {
        out.push((d.clone(), match place(w, d) {
            Ok(Some(p)) => p,
            Ok(None) => normalize(&below(d, w)),
            Err(()) => return None,
        }));
    }
    Some(out)
}

/// the first number of a group that is a text in quotes: a line of its own (freedom.rs)
pub(crate) const APART: u32 = u32::MAX;

#[derive(Default)]
struct Group {
    at: Vec<PathBuf>,
    /// where it stands as well once the row of && is over: the `cd` in it may not have run
    also: Vec<PathBuf>,
    /// a command of this row before the `cd`, so that it hangs on that one
    row: bool,
    /// the folders before the last `cd` of this row: what stands behind || runs where it failed
    fell: Vec<PathBuf>,
    /// ... and there was an || behind it
    or: bool,
}
impl Group {
    fn new(at: Vec<PathBuf>) -> Group {
        Group { at, ..Group::default() }
    }
    /// the next command of this group, or the next bracket in it, stands behind this sign (`hung`: behind a bracket; `seen`: where the
    /// line has been so far)
    fn step(&mut self, join: char, hung: bool, seen: &[PathBuf]) {
        match join {
            // (`cd a && ls | sort && y`: a pipe is one link of the row, not its end)
            '&' | '|' => self.row |= hung,
            'o' => {
                add(&mut self.at, &std::mem::take(&mut self.also));
                (self.row, self.or) = (true, true);
            }
            _ => {
                add(&mut self.at, &std::mem::take(&mut self.also));
                self.fell.clear();
                (self.row, self.or) = (false, false);
                // (the whole row before an & ran beside, loops and brackets with it: the line goes on from where that began)
                if join == 'b' {
                    add(&mut self.at, seen);
                }
            }
        }
    }
    /// where a bracket in it begins that stands behind this sign
    fn inside(&self, join: char) -> Vec<PathBuf> {
        let mut at = self.at.clone();
        if join != '&' || self.or {
            add(&mut at, &self.also);
        }
        if self.or {
            add(&mut at, &self.fell);
        }
        at
    }
}

/// the commands of a line, each with the folders it may stand in
pub(crate) fn laid(line: &str, base: &Path) -> Vec<Laid> {
    let mut l = laid_as(line, base, true);
    // (`it\'s`: a quote to one shell and none to the other. Both ways are looked at)
    if line.contains("\\'") || line.contains("\\\"") {
        l.extend(laid_as(line, base, false));
    }
    l
}
fn laid_as(line: &str, base: &Path, ps: bool) -> Vec<Laid> {
    let (main, _) = carried(line);
    let own = commands_as(&main, 0, ps);
    let low = main.to_lowercase();
    // (a text for another shell is a line of its own, and these words change what `cd` means)
    let mut lost = main.contains("<<") || low.contains("cdpath") || own.iter().any(|c| c.how.odd);
    let pwd = !low.contains("pwd=");
    // (blocks that are open, and one whose end cannot be told)
    let (mut depth, mut open) = (0, false);
    let mut seen = vec![base.to_path_buf()];
    // (the line itself, also when it begins with a bracket)
    let mut groups: HashMap<Vec<u32>, Group> = HashMap::from([(vec![], Group::new(seen.clone()))]);
    // (a command before this one may have taken a folder away)
    let mut changed = false;
    let mut last: Vec<u32> = vec![];
    let signs: Vec<(char, Vec<u32>)> = own.iter().map(|c| (c.how.join, c.how.group.clone())).collect();
    let mut out: Vec<Laid> = vec![];
    for (i, c) in own.into_iter().enumerate() {
        let before = out.last().map(|l| &l.c);
        let more = rest_of(before, &c) || c.how.join == 'r';
        // (a line that goes on behind a \ )
        let on = before.is_some_and(|b| b.raw.last().is_some_and(|w| w.ends_with('\\')));
        let single = on && before.is_some_and(|b| b.raw.len() == 1 && b.raw[0] == "\\");
        let join = if single { before.map(|b| b.how.join).unwrap_or(';') } else { c.how.join };
        let path = c.how.group.clone();
        // (a text in quotes: it may be run from any folder the line has been in)
        let least = if path.first() == Some(&APART) { 2 } else { 0 };
        if !groups.contains_key(&path[..least]) {
            groups.insert(path[..least].to_vec(), Group::new(seen.clone()));
        }
        let known = (least..=path.len()).rev().find(|n| groups.contains_key(&path[..*n])).unwrap_or(least);
        if !more && (!on || single) && c.how.join != 't' {
            groups.get_mut(&path[..known]).unwrap().step(join, last != path[..known], &seen);
        }
        for n in known..path.len() {
            let at = groups[&path[..n]].inside(if n == known { join } else { '&' });
            groups.insert(path[..n + 1].to_vec(), Group::new(at));
        }
        let (n, ever) = turns(&c);
        let loose = open || depth > 0 || n != 0 || ever;
        depth += n;
        open |= ever || depth < 0;
        let (p, rest) = called(&c.low).unwrap_or(("", &[]));
        lost |= LOSES.contains(&p);
        let whole = lost || c.how.fed || c.how.tail;
        let g = &groups[&path];
        let mut at = if whole { seen.clone() } else { g.at.clone() };
        if g.or {
            add(&mut at, &g.fell);
        }
        // the words behind a `cd`, also where one shell takes `cd..` for one
        let end = c.how.note.unwrap_or(c.raw.len());
        let glued = ["chdir", "cd"].iter().find_map(|h| c.low[0].strip_prefix(h)).filter(|r| r.starts_with(['.', '/', '\\'])).map(|r| c.raw[0][c.raw[0].len() - r.len()..].to_string());
        let words = if more || end == 0 {
            None
        } else if GOES.contains(&p) {
            Some(c.raw[(c.raw.len() - rest.len()).min(end)..end].to_vec())
        } else {
            glued.map(|w| vec![w])
        };
        let goes = words.is_some();
        if let Some(words) = words {
            let a = aim(&words, pwd);
            lost |= a.odd || loose || c.how.brace;
            let ways = a.to.as_ref().and_then(|w| {
                let mut l = led(w, &at)?;
                // (what a shell makes of it that takes the \ away)
                if cfg!(windows) && w.contains('\\') {
                    l.extend(led(&w.replace('\\', ""), &at).unwrap_or_default());
                }
                Some(l)
            });
            match ways {
                None => lost = true,
                Some(ways) => {
                    let mut to = vec![];
                    for (_, p) in &ways {
                        // (a link: some programs go up from where it leads to)
                        let real = realpath(p).ok().filter(|r| !same_path(r, p));
                        add(&mut to, std::slice::from_ref(p));
                        add(&mut to, &real.into_iter().collect::<Vec<_>>());
                    }
                    add(&mut seen, &to);
                    // (for PowerShell brackets are no folder of their own: what is done in them lasts)
                    for n in least..path.len() {
                        if let Some(g) = groups.get_mut(&path[..n]) {
                            add(&mut g.at, &to);
                        }
                    }
                    let mut next = signs[i + 1..].iter().skip_while(|s| s.0 == 'r');
                    let piped = join == '|' || next.next().is_some_and(|s| s.0 == '|' && s.1.starts_with(&path));
                    let g = groups.get_mut(&path).unwrap();
                    if a.plain && matches!(c.raw[0].as_str(), "cd" | "pushd") && !(whole || lost || on || piped) {
                        g.at = to;
                        // (it may fail, or not be reached at all: the folder before it counts again behind the row)
                        let doubt = g.row || changed || a.opens;
                        for (d, p) in &ways {
                            add(&mut g.fell, std::slice::from_ref(d));
                            if doubt || !p.is_dir() {
                                add(&mut g.also, std::slice::from_ref(d));
                            }
                        }
                    } else {
                        add(&mut g.at, &to);
                    }
                }
            }
        }
        let looks = more && rest_of(before, &c) || looks(&c);
        if !more && end > 0 {
            groups.get_mut(&path).unwrap().row |= !goes;
            // (`then mkdir a`)
            let from = c.low.iter().take_while(|w| matches!(w.as_str(), "if" | "while" | "until" | "then" | "else" | "elif" | "do" | "!")).count();
            let (p, rest) = called(&c.low[from..]).unwrap_or(("", &[]));
            let sets = c.low.len() == 3 && c.low[0].starts_with('$') && c.low[1] == "=";
            changed |= !goes && !(sets || keeps(p, rest, looks) || turns(&c).0 < 0);
            if c.how.join != 't' {
                last = path;
            }
        }
        out.push(Laid { c, at, looks, idle: looks });
    }
    // (once it cannot be told any more, that holds for the whole line)
    if lost {
        for l in out.iter_mut() {
            add(&mut l.at, &seen);
        }
    }
    // what a command prints may be a place for the next one, and what it sets a word for all of them
    for i in 0..out.len() {
        let how = out[i].c.how.clone();
        let mut fed = how.fed || how.tail || out[i].c.low.iter().any(|w| w.contains('=') || w.starts_with('$'));
        for j in i + 1..out.len() {
            let n = &out[j];
            // (`(ls a; ls b) | xargs rm`: what comes out of the brackets, all of it)
            fed |= n.c.how.join == '|' && n.c.how.group.len() < how.group.len() && how.group.starts_with(&n.c.how.group);
        }
        for j in i + 1..out.len() {
            let n = &out[j];
            if rest_of(Some(&out[j - 1].c), &n.c) || n.c.how.join == 'r' {
                continue;
            }
            if n.c.how.join != '|' {
                break;
            }
            fed |= !n.looks || n.c.how.group != how.group || n.c.how.brace;
        }
        out[i].idle = out[i].looks && (!fed || how.note == Some(0));
    }
    // what a line only carries (a text that goes into a file, code for a language) names places too
    if main != line {
        let mut had: Vec<Vec<String>> = out.iter().map(|l| l.c.raw.clone()).collect();
        for c in commands_as(line, 0, ps) {
            if let Some(i) = had.iter().position(|r| *r == c.raw) {
                had.swap_remove(i);
                continue;
            }
            let looks = looks(&c);
            out.push(Laid { c, at: seen.clone(), looks, idle: false });
        }
    }
    out
}

/// the folders from which a word of the line may be read
pub(crate) fn of_word(all: &[Laid], w: &str, base: &Path) -> Vec<PathBuf> {
    let low = w.to_lowercase();
    let mut at = vec![];
    for l in all.iter().filter(|l| l.c.low.iter().any(|x| x.contains(&low))) {
        add(&mut at, &l.at);
    }
    if at.is_empty() {
        at.push(base.to_path_buf());
        for l in all {
            add(&mut at, &l.at);
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "command -> the folders", for the commands that are no `cd`
    fn of(line: &str, base: &Path) -> Vec<(String, Vec<String>)> {
        let name = |p: &PathBuf| p.strip_prefix(base).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or("OUT".into());
        laid(line, base).iter().filter(|l| !GOES.contains(&l.c.low[0].as_str())).map(|l| (l.c.raw[0].clone(), l.at.iter().map(name).collect())).collect()
    }
    #[test]
    fn a_command_stands_where_the_cd_before_it_led() {
        let d = realpath(&std::env::temp_dir()).unwrap_or(std::env::temp_dir()).join(format!("vabrik-stands-{}", rand_hex(4)));
        std::fs::create_dir_all(d.join("a").join("b")).unwrap();
        std::fs::create_dir_all(d.join("c")).unwrap();
        let one = |line: &str, want: &[(&str, &[&str])]| {
            let got = of(line, &d);
            let want: Vec<(String, Vec<String>)> = want.iter().map(|(p, l)| (p.to_string(), l.iter().map(|x| x.to_string()).collect())).collect();
            assert_eq!(got, want, "{}", line);
        };
        // sure: the folder is there, and nothing stands before it
        one("ls; cd a/b && y; z", &[("ls", &[""]), ("y", &["a/b"]), ("z", &["a/b"])]);
        one("cd a\ncd b\ny", &[("y", &["a/b"])]);
        one("cd a/b; cd ..; y", &[("y", &["a"])]);
        one(&format!("cd \"{}\" && y", d.join("a").to_string_lossy().replace('\\', "/")), &[("y", &["a"])]);
        let l = of("cd a && python - \"$(cygpath -w x.py)\" <<'E'\nimport os\nE\ny", &d);
        assert!(l[0] == ("python".into(), vec!["a".into()]) && l[1] == ("y".into(), vec!["a".into()]), "{:?}", l);
        // brackets: what is done to the folder ends with them (and lasts in PowerShell)
        one("(cd a/b && y); z", &[("y", &["a/b"]), ("z", &["", "a/b"])]);
        one("cd a && (cd b && y); w", &[("y", &["a/b"]), ("w", &["a", "a/b"])]);
        for line in [
            "cd a/b # go there\ny", "# don't stay\ncd a/b && y", "set -e\ncd a/b\ny", "mkdir -p q; cd a/b; y", "npm install; cd a/b; y", "git add -A; cd a/b; y", "cd \"$PWD/a/b\" && y", "cd \"$(pwd)/a/b\" && y",
            "(cd a/b && y) 2>&1 | tail -3", "(cd a/b && y) > log.txt", "(cd a/b && y) # so", "if [ ! -d q ]; then mkdir q; fi\ncd a/b\ny", "for i in 1 2; do x; done; cd a/b && y", "if x; then\nz\nfi\ncd a/b && y", "cd a/b && y &> log", "cd a/b && x &> log; y",
            "cd a/b && x 2>&1 | tail -1 && y", "cd a/b && x | # so\ntail -1; y", "cd -- a/b; y", "$d = \"q\"; cd a/b; y", "cd a/b && y >&2",
        ] {
            let l = of(line, &d);
            assert_eq!(l.iter().find(|x| x.0 == "y").map(|x| x.1.clone()), Some(vec!["a/b".to_string()]), "{:?} {:?}", line, l);
        }
        one("bash -c 'cd a/b && y'", &[("bash", &[""]), ("y", &["a/b"])]);
        one("x > log 2>&1 && y", &[("x", &[""]), ("1", &[""]), ("y", &[""])]);
        // not sure: both
        one("cd none; y", &[("y", &["none", ""])]);
        one("cd none && y; z", &[("y", &["none"]), ("z", &["none", ""])]);
        one("cd none && y | z && w; v", &[("y", &["none"]), ("z", &["none"]), ("w", &["none"]), ("v", &["none", ""])]);
        one("x && cd a && y; z", &[("x", &[""]), ("y", &["a"]), ("z", &["a", ""])]);
        one("x || cd a; y", &[("x", &[""]), ("y", &["a", ""])]);
        one("cd a || x; y", &[("x", &["a", ""]), ("y", &["a"])]);
        one("cd a || echo no && y; ls", &[("echo", &["a", ""]), ("y", &["a", ""]), ("ls", &["a"])]);
        one("rm -r a; cd a; y", &[("rm", &[""]), ("y", &["a", ""])]);
        one("rm -r a; cd a && y; z", &[("rm", &[""]), ("y", &["a"]), ("z", &["a", ""])]);
        for line in ["if x; then\ncd a/b\nfi\ny", "x &&\ncd a/b\ny", "f() { cd a/b; }; y", "cd $D; y", "x | cd a/b; y", "x && \\\ncd a/b; y", "pushd a/b; popd; y", "cd - ; y", "bash <<E\ncd a/b\nE\ny",
            // a pipe or an & puts it beside the line, a comment is none, and a bracket is a command too
            "cd a/b | cat; y", "cd a/b |& cat; y", "cd a/b 2>&1 | tail -1; y", "cd a/b | tee log; y", "cd a/b | (cat); y", "cd a/b | # so\ncat; y", "cd a/b & y", "cd a/b && ls & y", "cd a/b&\ny", "cd a/b && (x; z) & y",
            "cd a/b && ((x); z) & y", "cd a/b && (ls;) & y", "cd a/b && (x\n) &\ny", "cd a/b && { x; } & z; y", "cd a/b && { ls; } > log 2>&1 & y", "cd a/b && for i in 1 2; do x; done & y",
            "cd a/b && if x; then z; fi & y", "cd a/b && while x; do z; done &\ny", "(cd a/b && (x; ) & y)", "cd '$PWD/a/b'; y", "cd '$(pwd)/a/b'; y", "cd a/b & (y)", "true # ; cd a/b\ny", "true # it's\ny # it's\ncd a/b", "(false) && cd a/b; y", "(true) && cd a/b; y", "(false) 2>/dev/null && cd a/b; y", "`false` && cd a/b; y",
            "false && cd a/b || true && (y)", "false && cd a/b || true && y",
            // what one of the shells reads in another way
            "echo a\\; cd a/b; y", "echo a\\&cd a/b; y", "echo a\\\ncd a/b; y", "cd a\\b; y", "cd a/b; cd..; cd..; y", "cd a/b; cd ../..; y", "cd -x a/b; y", "pushd -n a/b; y", "Set-Location a/b -WhatIf; y", "sl a/b; y",
            "CD a/b; y", "cd ~; y", "cd a/b >/none/x; y", "echo $'a\\'; cd a/b; \\''; y", "echo a`; cd a/b; y", "echo \"a\\\" b\"; cd a/b; y", "cd /d a/b; y", "cd 'a/b '; y", "cd a/b.; y", "if x; then rm -r a; fi\ncd a/b\ny",
            // blocks
            "if false; then if true; then x; fi; cd a/b; fi; y", "case a in b) cd a/b;; esac; y", "for i in 1; do x; done && cd a/b; y", "python clean.py; cd a/b; y", "npm run clean; cd a/b; y"] {
            let l = of(line, &d);
            let y = l.iter().find(|x| x.0 == "y").unwrap();
            assert!(y.1.contains(&String::new()), "{} {:?}", line, l);
        }
        // what stands behind the bracket is read from outside it, and so is what comes out of one
        for line in ["(cd a/b; ) >../../y", "(cd a/b\n) >>../../y", "(cd a/b && ls;) 2>../../y", "$(cd a/b;) >../../y", "(cd a/b && ls) > ../../y", "rm $(cd a/b && ls) ../../y", "rm (cd a/b; ls) ../../y"] {
            let l = laid(line, &d);
            assert!(l.iter().filter(|x| x.c.raw.iter().any(|w| w.contains("../../y"))).all(|x| x.at.contains(&d) && !x.idle), "{}", line);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn brackets_last_in_powershell() {
        let d = std::env::temp_dir();
        for line in ["(cd a/b); y", "$x = $(cd a/b; ls); y", "((cd a/b)); y"] {
            let l = of(line, &d);
            assert!(l.iter().filter(|x| x.0 == "y").all(|x| x.1.contains(&"a/b".to_string()) && x.1.contains(&String::new())), "{} {:?}", line, l);
        }
    }
    #[test]
    fn what_only_looks_changes_nothing() {
        let d = PathBuf::from(if cfg!(windows) { "C:\\none" } else { "/none" });
        let idle = |line: &str| laid(line, &d).iter().find(|l| l.c.raw.iter().any(|w| w.contains("../x"))).unwrap().idle;
        for line in ["ls ../x; rm a", "ls ../x 2>/dev/null | head -3; rm a", "grep -c a ../x && make", "cat ../x 2>&1 | tail -1; make", "[ -f ../x ] && make"] {
            assert!(idle(line), "{}", line);
        }
        for line in [
            "ls ../x | xargs rm", "(ls ../x; ls b) | xargs rm", "(ls ../x) 2>&1 | xargs rm", "ls ../x 2>&1 | xargs rm", "ls ../x | (cd a; xargs rm)", "ls ../x | { cat; } | xargs rm", "rm $(ls ../x)", "rm `ls ../x`", "F=../x; rm $F", "echo a > ../x", "sort -o ../x a", "uniq a ../x", "find ../x -delete",
            "sed -i s/a/b/ ../x", "ls ../x | while read f; do rm $f; done", "for f in ../x/*; do rm $f; done", "cat a | tee ../x", "python - <<'E'\nopen('../x')\nE",
        ] {
            assert!(!idle(line), "{}", line);
        }
    }
}
