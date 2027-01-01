// What a command does, as far as its words tell, for the mode Auto (freedom.rs). So the everyday work of a project goes ahead: git in the
// folder, packages, downloads, clearing a build folder, ending and starting the project's own program, an emulator. What asks is
// what others see or what cannot be taken back: a push, publishing, signing in, sending something out, work that is not committed,
// a whole folder of files, a program that is not the project's, a phone. What is not known here asks.
// Pure reading of words. What it cannot see (what a program does that the command starts) is said in freedom.rs and docs/SECURITY.md.
use crate::rules::{prog, within};
use crate::projects::one_line;
use crate::util::{inside, off_pc, same_path};
use std::path::{Path, PathBuf};

/// where the command runs
pub struct Here<'a> {
    /// the chat's folder, or the role's own copy
    pub own: &'a Path,
    /// where in it
    pub at: &'a Path,
    /// ... and whether that is sure: a `cd` before it may have led to a place that cannot be told
    pub sure: bool,
    /// a role's own copy of the project: what is deleted there is still in the project
    pub copy: bool,
    /// a project that stays on this PC: nothing that goes to the internet goes ahead
    pub locked: bool,
    /// the whole command in small letters
    pub low: &'a str,
}
#[derive(Debug, PartialEq)]
pub enum Says {
    Go,
    Ask(String),
    /// not a program that is known here
    Pass,
}
use Says::{Ask, Go, Pass};
fn ask(w: &str) -> Says {
    Ask(w.into())
}
const NET: &str = "it goes to the internet, and this project stays on this PC";
/// what the folder for temporary files is called while a command is read
pub const SCRATCH: &str = "od-scratch";

/// one program with the words behind it, in small letters and as they were written (a curl knows -f and -F)
pub fn says(p: &str, rest: &[String], raw: &[String], h: &Here) -> Says {
    match p {
        "git" => git(rest, raw, h),
        "gh" => gh(rest, h),
        "curl" | "wget" | "iwr" | "irm" | "invoke-webrequest" | "invoke-restmethod" => fetch(p, raw, h),
        "ssh" | "scp" | "sftp" | "ftp" | "telnet" | "nc" | "ncat" | "netcat" | "bitsadmin" | "start-bitstransfer" | "nslookup" => Ask(format!("it works with another computer or device ({})", p)),
        "ping" | "tracert" | "host" | "dig" | "resolve-dnsname" | "test-connection" | "test-netconnection" | "tnc" if raw.iter().any(|w| w.contains(['$', '`', '(', '+'])) || h.low.contains("$(") || h.low.contains('`') => {
            ask("it asks for an address that cannot be told from its text")
        }
        "ping" | "tracert" | "host" | "dig" | "resolve-dnsname" | "test-connection" | "test-netconnection" | "tnc" if !h.locked || rest.iter().any(|w| loopback(w)) => Go,
        "host" | "dig" | "resolve-dnsname" | "test-connection" | "test-netconnection" | "tnc" => ask(NET),
        "mv" | "move" | "move-item" | "mi" if !h.copy && rest.iter().filter(|w| !w.starts_with('-')).skip(1).any(|w| w.split(['/', '\\']).next() == Some(SCRATCH)) && !rest.iter().find(|w| !w.starts_with('-')).is_some_and(|w| w.starts_with(SCRATCH)) => {
            ask("it moves something out of the folder, to where it is cleared away")
        }
        "tar" if rest.iter().any(|w| w == "--remove-files") => ask("it deletes what it packs (tar)"),
        "rm" | "del" | "erase" | "rd" | "rmdir" | "remove-item" | "ri" | "rimraf" | "shred" | "format" | "cipher" => deletes(p, rest, raw, h),
        "taskkill" | "tskill" | "stop-process" | "spps" | "pkill" | "killall" => ends(p, rest, h),
        "fuser" if raw.iter().any(|w| w == "--kill" || w.starts_with('-') && !w.starts_with("--") && w.contains('k')) => ask("it ends or starts programs (fuser)"),
        "make" | "gmake" | "nmake" | "mingw32-make" | "ninja" if rest.iter().any(|w| matches!(w.as_str(), "install" | "uninstall")) && !rest.iter().any(|w| ["destdir=", "prefix="].iter().any(|x| w.starts_with(x))) => Ask(format!("it installs something for more than this folder ({} install)", p)),
        "code" | "code-insiders" | "codium" | "cursor" if rest.iter().any(|w| w.starts_with("--install-extension") || w.starts_with("--uninstall-extension")) => Ask(format!("it installs something for more than this folder ({})", p)),
        "start" | "start-process" | "saps" | "ii" | "invoke-item" => starts(rest, h),
        "xdg-open" | "gio" => starts(raw, h),
        "adb" => adb(rest),
        "find" | "fd" | "fdfind" => finds(rest, raw, h),
        "emulator" if !rest.iter().any(|w| w.contains("wipe")) => Go,
        "docker" | "podman" => docker(p, rest),
        "wsl" if !rest.is_empty() && rest.iter().all(|w| ["-l", "-v", "--list", "--verbose", "--status", "--version", "--running", "--all", "-q", "--quiet"].contains(&w.as_str())) => Go,
        "winget" | "choco" if matches!(rest.first().map(String::as_str), Some("list" | "search" | "show")) => Go,
        "apt" | "apt-get" | "apt-cache" | "dnf" | "yum" | "zypper" | "snap" | "flatpak" if matches!(rest.first().map(String::as_str), Some("list" | "search" | "show" | "info" | "policy")) => Go,
        "dpkg" | "rpm" if matches!(raw.first().map(String::as_str), Some("-l" | "-L" | "-s" | "-S" | "-q" | "-qa" | "-qi" | "-ql" | "--list" | "--status" | "--print-architecture")) => Go,
        "winget" | "choco" => Ask(format!("it installs something ({})", p)),
        "set-executionpolicy" if rest.iter().any(|w| w == "process") => Go,
        "python" | "python3" | "py" => match rest.iter().take(4).position(|w| w == "-m").and_then(|i| Some((rest.get(i + 1)?, &rest[i + 2..], raw.get(i + 2..)?))) {
            Some((m, rest, raw)) if m == "pip" => packages("pip", rest, raw, h),
            Some((m, ..)) if m == "twine" => ask("it publishes something (twine)"),
            _ if rest.first().is_some_and(|w| w == "setup.py") && rest.get(1).is_some_and(|w| w == "install") && !rest.iter().any(|w| w.starts_with("--prefix") || w.starts_with("--root")) => ask("it installs something for more than this folder (setup.py install)"),
            _ => Pass,
        },
        "make" | "gmake" | "nmake" | "mingw32-make" | "just" | "task" | "rake" | "ant" | "gulp" | "grunt" | "nx" | "turbo" | "mvn" | "mvnw" if rest.iter().any(|w| !w.starts_with('-') && ["deploy", "publish", "upload"].iter().any(|x| w.contains(x))) => {
            Ask(format!("it publishes something ({})", p))
        }
        "psql" | "mysql" | "mariadb" | "mongosh" | "mongo" | "redis-cli" | "sqlcmd" | "mysqladmin" | "dropdb" | "dropuser" => database(p, rest, raw, h),
        _ => packages(p, rest, raw, h),
    }
}
/// a database lies outside the folder: to look into one of this PC is fine, more is not
fn database(p: &str, rest: &[String], raw: &[String], h: &Here) -> Says {
    let changes = p.starts_with("drop") || p == "mysqladmin" || h.low.contains('<')
        || rest.iter().any(|w| matches!(w.as_str(), "-f" | "--file" | "-i") || w.starts_with("--file=") || w.split(|c: char| !c.is_ascii_alphanumeric()).any(|x| {
            ["drop", "delete", "del", "truncate", "alter", "update", "insert", "create", "grant", "revoke", "copy", "flushall", "flushdb", "set", "remove", "shutdown", "deletemany", "deleteone"].contains(&x)
        }));
    let host = raw.iter().enumerate().find_map(|(i, w)| match w.as_str() {
        "-h" | "--host" | "-S" => raw.get(i + 1).cloned(),
        w => w.strip_prefix("--host=").or_else(|| w.strip_prefix("-h").filter(|_| !w.starts_with("-he"))).map(String::from),
    });
    if host.is_some_and(|w| !loopback(&w)) {
        Ask(format!("it works with another computer ({})", p))
    } else if changes {
        Ask(format!("it may change a database ({})", p))
    } else {
        Pass
    }
}

// ---------------------------------------------------------------- git and GitHub
/// they look, or what they change in this folder git can bring back
const GIT: [&str; 47] = [
    "status", "log", "diff", "show", "blame", "annotate", "shortlog", "describe", "rev-parse", "rev-list", "ls-files", "ls-tree", "ls-remote", "cat-file", "grep", "name-rev", "merge-base", "show-ref", "show-branch", "for-each-ref",
    "check-ignore", "check-attr", "count-objects", "diff-tree", "diff-index", "diff-files", "var", "whatchanged", "range-diff", "cherry", "version", "help", "bisect", "add", "commit", "init", "fetch", "pull", "clone", "mv", "revert",
    "cherry-pick", "merge", "rebase", "apply", "format-patch", "archive",
];
const LOSES: &str = "it throws away changes that are not committed";
fn git(rest: &[String], raw: &[String], h: &Here) -> Says {
    // (what stands before the command itself: -C folder, -c name=value, --no-pager)
    let mut i = 0;
    while let Some(w) = rest.get(i).filter(|w| w.starts_with('-')) {
        // (a setting for this one command may name a program: core.sshCommand, core.pager, diff.external)
        if raw.get(i).is_some_and(|w| w == "-c") && !rest.get(i + 1).is_some_and(|v| harmless(v.split('=').next().unwrap_or(""))) || w.starts_with("--config-env") || w.starts_with("--exec-path=") {
            return ask("it changes git's settings for this command (git -c)");
        }
        i += if matches!(w.as_str(), "-c" | "--git-dir" | "--work-tree" | "--namespace") { 2 } else { 1 };
    }
    let Some(sub) = rest.get(i).map(String::as_str) else { return Go };
    let (a, r) = (&rest[i + 1..], raw.get(i + 1..).unwrap_or_default());
    let has = |l: &[&str]| a.iter().any(|w| l.contains(&w.as_str()) || l.iter().any(|x| x.starts_with("--") && w.strip_prefix(x).is_some_and(|v| v.starts_with('='))));
    // one of these letters among the short options, as they were written
    let short = |l: &[char]| r.iter().any(|w| w.starts_with('-') && !w.starts_with("--") && w.contains(l));
    let first = a.iter().find(|w| !w.starts_with('-')).map(String::as_str).unwrap_or("");
    if h.locked && matches!(sub, "fetch" | "pull" | "clone" | "ls-remote" | "submodule") {
        return ask(NET);
    }
    // (an address can carry the words of a file along, and may be a computer of the house)
    if matches!(sub, "fetch" | "pull" | "clone" | "ls-remote" | "submodule") {
        if r.iter().any(|w| w.contains(['$', '`'])) {
            return ask("it fetches from an address that cannot be told from its text");
        }
        if r.iter().any(|w| w.contains("://") && !w.starts_with("file:") && near(w) && !loopback(w)) {
            return ask("it works with another computer in your network");
        }
    }
    let lost = |on: bool| if on { Ask(format!("{} (git {})", LOSES, sub)) } else { Go };
    // options that hand git another program to run
    let runs = has(&["--exec", "--upload-pack", "--receive-pack", "--open-files-in-pager", "--extcmd", "--config", "--template", "--remote"])
        || match sub { "rebase" => short(&['x']), "grep" => short(&['O']), "clone" => short(&['u', 'c']), "bisect" => first == "run", _ => false };
    if runs {
        return Ask(format!("it starts another program or changes git's settings (git {})", sub));
    }
    match sub {
        "push" | "send-email" | "request-pull" | "svn" => Ask(format!("it sends work out (git {})", sub)),
        "reset" => lost(has(&["--hard", "--merge", "--keep"])),
        // (-enode_modules is a name to leave out, and its n no "only show")
        "clean" => if r.iter().any(|w| w.starts_with('-') && !w.starts_with("--") && w[1..].split('e').next().is_some_and(|w| w.contains('n'))) || has(&["--dry-run"]) { Go } else { ask("it deletes files that git does not keep (git clean)") },
        // (a name may be a branch or a file: a file that is there would be put back to how it was)
        "checkout" => lost(has(&["--", ".", "--force", "--ours", "--theirs"]) || short(&['f', 'B']) || r.iter().any(|w| !w.starts_with('-') && !off_pc(Path::new(w)) && (!h.sure || h.at.join(w).exists()))),
        "restore" => lost(!(has(&["--staged"]) || short(&['S'])) || has(&["--worktree"]) || short(&['W'])),
        "switch" => lost(has(&["--force", "--discard-changes", "--force-create"]) || short(&['f', 'C'])),
        "stash" => lost(matches!(first, "drop" | "clear")),
        "rm" => lost((has(&["--force"]) || short(&['f'])) && !has(&["--cached"])),
        "branch" => if short(&['D', 'M', 'C', 'f']) || has(&["--force"]) { ask("it deletes or overwrites a branch (git branch)") } else { Go },
        "tag" => if short(&['f']) || has(&["--force"]) { ask("it overwrites a tag (git tag)") } else { Go },
        "reflog" => lost(matches!(first, "expire" | "delete" | "drop")),
        "gc" => lost(a.iter().any(|w| w.starts_with("--prune"))),
        "remote" => if matches!(first, "" | "show" | "get-url") { Go } else { ask("it changes where git sends the work (git remote)") },
        "worktree" => if matches!(first, "list" | "add") { Go } else { ask("it takes away another copy of the project (git worktree)") },
        "submodule" => if matches!(first, "" | "status" | "init" | "update" | "summary") { Go } else { ask("it changes the parts this project is made of (git submodule)") },
        "config" => {
            let said: Vec<&str> = a.iter().map(String::as_str).filter(|w| !w.starts_with('-')).collect();
            let reads = has(&["--get", "--get-all", "--get-regexp", "--list"]) || short(&['l']) || matches!(said.first(), Some(&"get" | &"list")) || said.len() < 2;
            let key = said.iter().find(|w| w.contains('.')).copied().unwrap_or("");
            let plain = harmless(key);
            if (reads && !has(&["--unset", "--unset-all", "--edit"]) && !short(&['e'])) || (plain && !has(&["--global", "--system"])) { Go } else { ask("it changes git's settings (git config)") }
        }
        "hash-object" if !short(&['w']) => Go,
        s if GIT.contains(&s) => Go,
        s => Ask(format!("Auto does not know what it does (git {})", one_line(s, 24))),
    }
}
/// settings of git that start nothing and lead nowhere
fn harmless(key: &str) -> bool {
    ["user.name", "user.email", "init.defaultbranch", "core.autocrlf", "core.eol", "core.longpaths", "core.filemode", "core.quotepath", "pull.rebase", "commit.gpgsign", "advice.detachedhead", "merge.conflictstyle", "diff.renames"].contains(&key) || key.starts_with("color.")
}
fn gh(rest: &[String], h: &Here) -> Says {
    let said: Vec<&str> = rest.iter().map(String::as_str).filter(|w| !w.starts_with('-')).collect();
    let (a, b) = (said.first().copied().unwrap_or(""), said.get(1).copied().unwrap_or(""));
    if rest.iter().any(|w| w.contains("token")) {
        return ask("it shows a sign-in (gh)");
    }
    if h.locked && !a.is_empty() {
        return ask(NET);
    }
    let looks = match a {
        "" | "version" | "help" | "status" | "search" => true,
        "auth" => b == "status",
        "api" => !b.contains("graphql") && !rest.iter().any(|w| w.starts_with("-x") || w.starts_with("-f") || ["--method", "--field", "--raw-field", "--input"].iter().any(|f| w.starts_with(f))),
        "pr" | "issue" | "run" | "release" | "repo" | "workflow" | "label" | "gist" | "cache" | "project" | "ruleset" => matches!(b, "view" | "list" | "status" | "diff" | "checks" | "watch" | "download" | "clone" | "checkout"),
        _ => false,
    };
    if looks { Go } else { Ask(format!("it changes something on GitHub (gh {})", one_line(&format!("{} {}", a, b), 30).trim())) }
}

// ---------------------------------------------------------------- the internet
/// the computer an address names, in small letters; "?" where that cannot be told
fn host(w: &str) -> String {
    let s = w.split_once("://").map_or(w, |x| x.1).to_ascii_lowercase();
    let s = s.split(['/', '?', '#']).next().unwrap_or("");
    let s = s.rsplit_once('@').map_or(s, |x| x.1);
    let s = match s.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => s.split(':').next().unwrap_or(""),
    };
    if s.is_empty() || s.contains(|c: char| !(c.is_ascii_alphanumeric() || ".-:_".contains(c))) { "?".into() } else { s.trim_end_matches('.').to_string() }
}
/// this PC itself
pub fn loopback(w: &str) -> bool {
    let n = host(w);
    n == "localhost" || n.ends_with(".localhost") || n.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback())
}
/// another computer in the house, or a number that may be one
fn near(w: &str) -> bool {
    let n = host(w);
    let numbers = n.chars().all(|c| c.is_ascii_hexdigit() || ".:x".contains(c)) && n.contains(|c: char| c.is_ascii_digit());
    let public = n.parse::<std::net::Ipv4Addr>().is_ok_and(|a| !(a.is_private() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || a.octets()[0] == 100));
    n == "?" || !n.contains('.') || (numbers && !public) || [".local", ".lan", ".home", ".internal", ".arpa"].iter().any(|e| n.ends_with(e))
}
/// an address of the internet, as far as its text tells
pub fn public(w: &str) -> bool {
    !near(w) && !loopback(w)
}
/// the addresses in a text, each up to the sign that ends it
pub fn addresses(t: &str) -> Vec<&str> {
    t.match_indices("://")
        .map(|(i, _)| {
            let w = &t[t[..i].rfind(|c: char| !c.is_ascii_alphabetic()).map_or(0, |n| n + t[n..].chars().next().map_or(1, char::len_utf8))..];
            &w[..w.find(|c: char| c.is_whitespace() || "\"'`)>,;".contains(c)).unwrap_or(w.len())]
        })
        .collect()
}
/// options of curl that take a word of their own: one letter each, as they are written
const CURL: &str = "AbcCdDeEFhHKmoPQrtTuUwxXyYz";
const LONG: [&str; 22] = [
    "--output", "--header", "--max-time", "--retry", "--connect-timeout", "--user-agent", "--write-out", "--referer", "--retry-delay", "--range", "--output-dir", "--cookie-jar", "--limit-rate", "--max-filesize", "--retry-max-time",
    "--request", "--output-document", "--directory-prefix", "--tries", "--timeout", "--output-file", "--user",
];
fn fetch(p: &str, raw: &[String], h: &Here) -> Says {
    const OUT: &str = "it sends something out";
    const SIGNS: &str = "it signs in somewhere";
    let ps = matches!(p, "iwr" | "irm" | "invoke-webrequest" | "invoke-restmethod") || raw.iter().any(|w| ["-outfile", "-usebasicparsing", "-uri"].iter().any(|x| w.eq_ignore_ascii_case(x)));
    let (mut to, mut sends, mut signs, mut odd): (Vec<&str>, bool, bool, bool) = (vec![], false, false, false);
    let looks = |m: &str| m.is_empty() || m.eq_ignore_ascii_case("get") || m.eq_ignore_ascii_case("head");
    let mut i = 0;
    while i < raw.len() {
        let (w, next) = (raw[i].as_str(), raw.get(i + 1).map(String::as_str).unwrap_or(""));
        i += 1;
        if w.contains('>') {
            i += w.ends_with('>') as usize;
        } else if w == "-" || w.is_empty() {
        } else if ps && w.starts_with('-') {
            let l = w.to_ascii_lowercase();
            let (l, next, own) = l.split_once(':').map_or((l.clone(), next.to_string(), false), |(a, b)| (a.to_string(), b.to_string(), true));
            let is = |n: &str| l.len() >= 3 && n.starts_with(&l);
            sends |= (is("-method") && !looks(&next)) || is("-body") || is("-infile") || is("-form");
            signs |= is("-credential") || is("-usedefaultcredentials") || is("-certificate") || is("-token");
            odd |= is("-proxy");
            i += !own as usize * ["-method", "-outfile", "-timeoutsec", "-useragent", "-headers", "-maximumredirection", "-contenttype", "-sessionvariable", "-websession"].iter().any(|n| is(n)) as usize;
        } else if w.starts_with("--") {
            let (n, v) = w.split_once('=').map_or((w, None), |(n, v)| (n, Some(v)));
            let v = v.unwrap_or(next);
            sends |= ["--data", "--form", "--upload-file", "--json", "--url-query", "--post-", "--body-"].iter().any(|x| n.starts_with(x)) || (matches!(n, "--request" | "--method") && !looks(v));
            signs |= ["--user", "--netrc", "--config", "--cookie", "--cert", "--key", "--oauth2", "--password", "--http-user", "--http-pass", "--load-cookies", "--aws"].iter().any(|x| n.starts_with(x)) && !matches!(n, "--user-agent" | "--cookie-jar");
            odd |= ["--proxy", "--resolve", "--connect-to", "--socks", "--preproxy", "--input-file", "--execute", "--unix-socket"].iter().any(|x| n.starts_with(x));
            i += (!w.contains('=') && LONG.contains(&n)) as usize;
        } else if w.starts_with('-') && p == "curl" {
            let mut it = w[1..].char_indices();
            while let Some((k, c)) = it.next() {
                let takes = CURL.contains(c);
                let v = if !takes { "" } else if w.len() > k + 2 { &w[k + 2..] } else { i += 1; next };
                sends |= matches!(c, 'd' | 'F' | 'T') || (c == 'X' && !looks(v.trim_start_matches('=')));
                signs |= matches!(c, 'u' | 'n' | 'K' | 'b' | 'E');
                odd |= matches!(c, 'x' | 'Q');
                if takes {
                    break;
                }
            }
        } else if w.starts_with('-') {
            odd |= w == "-i" || w == "-e";
            i += ["-O", "-P", "-o", "-a", "-t", "-T", "-U", "-Q", "-w"].contains(&w) as usize;
        } else {
            to.push(w);
        }
    }
    if to.is_empty() {
        return if sends || signs || odd { ask("it fetches from an address that cannot be told from its text") } else if h.low.contains(['$', '`']) { ask("it fetches from an address that cannot be told from its text") } else { Go };
    }
    // (a word that only a variable knows may stand in the path, not in the name of the computer)
    let plain = |w: &str| !w.split_once("://").map_or(w, |x| x.1).split('/').next().unwrap_or("").contains(['$', '`']);
    if !odd && to.iter().all(|w| plain(w) && loopback(w)) {
        return Go;
    }
    if h.locked {
        return ask(NET);
    }
    if signs || ["authorization", "bearer ", "cookie:", "x-api-key", "private-token"].iter().any(|w| h.low.contains(w)) {
        return ask(SIGNS);
    }
    if sends {
        return ask(OUT);
    }
    // (`cat a.txt` in it stands for what that prints; at the end of a line PowerShell means only "it goes on")
    let filled = !ps && h.low.match_indices('`').any(|(i, _)| !h.low[i + 1..].starts_with(['\r', '\n']));
    if odd || filled || raw.iter().any(|w| w.contains(['$', '`'])) || to.iter().any(|w| host(w) == "?") {
        return ask("it fetches from an address that cannot be told from its text");
    }
    if to.iter().any(|w| near(w) && !loopback(w)) {
        return ask("it works with another computer in your network");
    }
    // (an address can carry something along)
    if to.iter().any(|w| w.len() > 600 || w.split_once('?').is_some_and(|x| x.1.len() > 200)) || raw.iter().any(|w| w.contains('@') && w.contains("://")) {
        return ask(OUT);
    }
    Go
}

// ---------------------------------------------------------------- packages
/// words that hand something to others or sign in
const PUBLISH: [&str; 20] = [
    "publish", "unpublish", "login", "logout", "adduser", "add-user", "owner", "yank", "deprecate", "token", "access", "team", "dist-tag", "deploy", "upload", "release", "hook", "profile", "star", "whoami",
];
const FETCHES: [&str; 28] = [
    "install", "i", "ci", "add", "update", "up", "upgrade", "outdated", "audit", "view", "info", "search", "create", "init", "exec", "dlx", "x", "download", "get", "mod", "fetch", "restore", "sync", "pub", "lock", "pip", "require", "show",
];
/// programs that put a project online, by the name of their package
pub const ONLINE: [&str; 17] = ["vercel", "wrangler", "netlify", "netlify-cli", "firebase", "firebase-tools", "gh-pages", "surge", "serverless", "sls", "cdk", "flyctl", "fly", "railway", "ngrok", "localtunnel", "lt"];
fn packages(p: &str, rest: &[String], raw: &[String], h: &Here) -> Says {
    if !["npm", "npx", "pnpm", "yarn", "bun", "bunx", "uvx", "uv", "pip", "pip3", "cargo", "go", "dotnet", "mvn", "mvnw", "deno", "flutter", "dart", "bundle", "poetry", "composer"].contains(&p) {
        return Pass;
    }
    let said: Vec<&str> = rest.iter().map(String::as_str).filter(|w| !w.starts_with(['-', '+'])).collect();
    let sub = said.first().copied().unwrap_or("");
    let second = said.get(1).copied().unwrap_or("");
    // (npx, dlx, exec: the package is the program, and what stands behind it are its words)
    let at = match (p, sub) {
        ("npx" | "bunx" | "uvx", _) => Some(0),
        ("npm" | "pnpm" | "yarn" | "bun", "exec" | "dlx" | "x") => Some(1),
        _ => None,
    };
    if let Some(i) = at && let Some(name) = said.get(i) {
        let bare = name.strip_prefix('@').and_then(|n| n.split_once('/')).map_or(*name, |x| x.1);
        let bare = bare.split('@').next().unwrap_or(bare);
        if name.contains("claude-code") || name.contains("openai/codex") || name.contains("gemini-cli") {
            return Ask(format!("it starts another model ({})", one_line(name, 40)));
        }
        if ONLINE.contains(&bare) && !matches!(said.get(i + 1), Some(&"dev" | &"build" | &"init" | &"types" | &"check" | &"emulators:start" | &"serve")) || said[i + 1..].iter().any(|w| PUBLISH[..9].contains(w) || matches!(*w, "deploy" | "publish" | "upload") || w.contains("deploy")) || bare == "gh-pages" {
            return Ask(format!("it publishes something or signs in ({} {})", p, one_line(name, 40)));
        }
        if name.starts_with("supabase") && said[i + 1..].contains(&"push") {
            return Ask(format!("it changes a database that others use ({} {})", p, name));
        }
    }
    let whole = |w: &str| Ask(format!("it installs something for more than this folder ({} {})", p, w));
    match (p, sub) {
        // (a build into a folder, whatever its name says)
        ("dotnet", "publish") => return Go,
        ("dotnet", "tool" | "workload") | ("cargo", "install" | "uninstall") | ("go", "install") | ("uv", "tool" | "self" | "python") | ("deno", "upgrade") | ("bun", "upgrade") | ("flutter", "upgrade" | "install" | "channel" | "config" | "downgrade")
        | ("yarn", "global") | ("npm" | "pnpm" | "yarn" | "bun", "link") | ("pnpm", "setup" | "env") => return whole(sub),
        ("npm" | "pnpm" | "yarn" | "pip" | "pip3" | "poetry" | "composer" | "bundle" | "go", "config" | "set" | "env") if said.len() > 2 || (p != "go" && !matches!(second, "" | "get" | "list" | "info")) || rest.iter().any(|w| w == "-w") => {
            return Ask(format!("it changes the settings of {}", p));
        }
        _ => {}
    }
    let runs = matches!(p, "npm" | "pnpm" | "yarn" | "bun") && matches!(sub, "run" | "run-script" | "exec" | "workspace");
    let out = |w: &str| PUBLISH.contains(&w) || w.contains("publish") || w.contains("deploy");
    if (!matches!(p, "npx" | "bunx" | "uvx") && out(sub)) || ((runs || (p, sub) == ("yarn", "npm")) && out(second)) || (sub == "pub" && out(second)) || (p == "dotnet" && (sub, second) == ("nuget", "push")) {
        return Ask(format!("it publishes something or signs in ({} {})", p, one_line(if out(sub) { sub } else { second }, 24)));
    }
    if rest.iter().any(|w| matches!(w.as_str(), "-g" | "--global" | "--location=global")) && !matches!(p, "cargo" | "go" | "pip" | "pip3") {
        return whole("-g");
    }
    // (plain pip stays free: whether it stands in the project's own environment cannot be told from its text)
    if matches!(p, "pip" | "pip3") && rest.iter().any(|w| matches!(w.as_str(), "--user" | "--break-system-packages")) {
        return whole("--user");
    }
    if said.contains(&"prisma") && (said.contains(&"reset") || rest.iter().any(|w| w == "--force-reset")) {
        return Ask(format!("it may change a database ({} prisma)", p));
    }
    let fetches = matches!(p, "npx" | "bunx" | "uvx") || FETCHES.contains(&sub);
    if fetches && h.locked {
        return ask(NET);
    }
    let from = |w: &str| (w.contains("://") && !loopback(w)) || w.starts_with("git+") || w.starts_with("git@");
    if fetches && raw.iter().any(|w| from(w.split_once('=').map_or(w.as_str(), |x| x.1)) || from(w)) {
        return ask("it takes a package from an unusual place");
    }
    Go
}

// ---------------------------------------------------------------- deleting
/// folders that a build or a test makes again
const AGAIN: [&str; 40] = [
    "build", "dist", "out", "target", "bin", "obj", "node_modules", "__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache", ".tox", "coverage", "htmlcov", "tmp", "temp", ".tmp", ".temp", ".cache", "cache", ".next", ".nuxt", ".turbo",
    ".parcel-cache", ".vite", ".svelte-kit", ".gradle", "venv", ".venv", "debug", "release", ".dart_tool", ".eggs", "cmakefiles", "cmake-build-debug", "cmake-build-release", "test-results", "playwright-report", ".angular", ".expo",
];
/// ... and files of that kind
const LEFT: [&str; 20] = ["log", "tmp", "temp", "pyc", "pyo", "o", "obj", "class", "pdb", "ilk", "exp", "exe", "dll", "apk", "aab", "swp", "gcda", "gcno", "tsbuildinfo", "map"];
/// a folder that a build makes again, by its name in small letters; and a file of that kind
pub fn made_again(name: &str) -> bool {
    AGAIN.contains(&name) || name.ends_with(".egg-info")
}
pub fn left_over(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| LEFT.contains(&e))
}
fn deletes(p: &str, rest: &[String], raw: &[String], h: &Here) -> Says {
    const UNTOLD: &str = "it deletes something that cannot be told from its text";
    if matches!(p, "shred" | "format" | "cipher") {
        return Ask(format!("it deletes for good ({})", p));
    }
    let (mut deep, mut to, mut i): (bool, Vec<&str>, usize) = (p == "rimraf", vec![], 0);
    while i < rest.len() {
        let w = rest[i].as_str();
        i += 1;
        if w.contains('>') {
            i += w.ends_with('>') as usize;
        } else if w.starts_with('-') {
            deep |= (w.len() > 2 && "--recursive".starts_with(w)) || w.starts_with("-rec") || (w.len() <= 6 && w[1..].chars().all(|c| "rfivd".contains(c)) && w.contains('r'));
            i += ["-erroraction", "-ea", "-warningaction", "-include", "-exclude", "-filter"].contains(&w) as usize;
        } else if cfg!(windows) && w.starts_with('/') && w.len() <= 3 && p != "rm" {
            deep |= w == "/s";
        } else {
            // (on Linux `Src` and `src` are two folders)
            let own = if cfg!(windows) { w } else { raw.get(i - 1).map_or(w, String::as_str) };
            // (`my\ folder` is one name, and here it is two words)
            if p == "rm" && own.ends_with('\\') && i < rest.len() {
                return ask(UNTOLD);
            }
            to.extend(own.split(',').filter(|x| !x.is_empty()));
        }
    }
    // (`xargs -I{} rm {}`: what comes through the pipe)
    if to.is_empty() || to.iter().any(|t| t.contains(['$', '`', '%', '~', '|']) || t.contains("{}") || off_pc(Path::new(t))) {
        return ask(UNTOLD);
    }
    // (a role's own copy: whatever it names there, also by its whole place, but not the copy itself)
    let whole = |t: &str| Path::new(t).is_absolute().then(|| PathBuf::from(t)).or_else(|| crate::freedom::place(t, h.at).ok().flatten()).is_some_and(|p| within(&p, h.own) && inside(&p, h.own) && !same_path(&p, h.own));
    if h.copy && to.iter().all(|t| !t.contains("..") && (whole(t) || (!Path::new(t).is_absolute() && !t.starts_with(['/', '\\']) && within(&h.at.join(t), h.own)))) {
        return Go;
    }
    for t in to {
        let t = t.trim_start_matches("./").trim_start_matches(".\\").trim_end_matches(['/', '\\']);
        let segs: Vec<&str> = t.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".").collect();
        let last = segs.last().copied().unwrap_or("");
        let there = h.at.join(t);
        let all = |s: &str| matches!(s, "*" | "*.*" | ".*" | "**" | "?*");
        if last.is_empty() || (segs.len() == 1 && (all(last) || last == SCRATCH)) || same_path(&there, h.own) || inside(h.own, &there) {
            return ask("it deletes everything in the folder");
        }
        let scratch = segs[0] == SCRATCH && !all(last);
        let again = segs.iter().any(|s| AGAIN.contains(s) || s.ends_with(".egg-info")) || last.rsplit_once('.').is_some_and(|(_, e)| LEFT.contains(&e));
        let many = last.contains(['*', '?', '[']);
        // (a shell takes a \ away: sr\c is src)
        let folder = there.is_dir() || (t.contains('\\') && h.at.join(t.replace('\\', "")).is_dir());
        if !(scratch || again) && (many || (deep && (!h.sure || folder))) {
            // (of a long place the end says which one it is)
            let t = t.replace(SCRATCH, "Temp");
            let n = t.chars().count();
            let name = one_line(&if n > 40 { format!("...{}", t.chars().skip(n - 37).collect::<String>()) } else { t.clone() }, 40);
            return Ask(if many { format!("it deletes many files at once ({})", name) } else { format!("it deletes a whole folder ({})", name) });
        }
    }
    Go
}

/// `find` deletes too, and runs a command for each file: what a build made may go, by its name
fn finds(rest: &[String], raw: &[String], h: &Here) -> Says {
    let runs: Vec<usize> = (0..rest.len()).filter(|i| matches!(rest[*i].as_str(), "-exec" | "-execdir" | "-ok" | "-okdir" | "-x" | "--exec" | "--exec-batch") && *i + 1 < rest.len()).collect();
    // (each of them goes to its `;` or `+`; `-exec env rm` is rm as well)
    let runs: Vec<(&str, &[String], &[String])> = runs.into_iter().map(|i| {
        let end = rest[i + 1..].iter().position(|w| matches!(w.as_str(), ";" | "+")).map_or(rest.len(), |n| i + 1 + n);
        let (p, r) = crate::freedom::called(&rest[i + 1..end]).unwrap_or((prog(&rest[i + 1]), &rest[(i + 2).min(end)..end]));
        (p, r, &raw[end - r.len()..end])
    }).collect();
    let rm = |p: &str| matches!(p, "rm" | "rmdir" | "del" | "unlink");
    let del = runs.iter().any(|r| rm(r.0));
    if rest.iter().any(|w| w == "-delete") || del {
        let names: Vec<&str> = rest.iter().zip(rest.iter().skip(1)).filter(|(a, _)| matches!(a.as_str(), "-name" | "-iname")).map(|x| x.1.as_str()).collect();
        let made = |n: &&str| AGAIN.contains(n) || n.strip_prefix("*.").is_some_and(|e| LEFT.contains(&e));
        // (`-exec rm -rf src {} +`: one that the names do not speak of)
        let more = runs.iter().any(|r| rm(r.0) && r.1.iter().any(|w| !w.starts_with('-') && w != "{}"));
        let others = runs.iter().any(|r| !rm(r.0) && !matches!(says(r.0, r.1, r.2, h), Go));
        return if !more && !others && !names.is_empty() && names.iter().all(made) && !rest.iter().any(|w| matches!(w.as_str(), "-not" | "!" | "-o" | "-or")) { Go } else { ask("it deletes many files at once (find)") };
    }
    let mut go = !runs.is_empty();
    for (p, rest, raw) in runs {
        match says(p, rest, raw, h) {
            Ask(w) => return Ask(w),
            Go => {}
            Pass => go = false,
        }
    }
    if go { Go } else { Pass }
}

// ---------------------------------------------------------------- programs, devices
/// it ends programs: the project's own, by the place each of them runs from, go ahead; and one that does not run at all
fn ends(p: &str, rest: &[String], h: &Here) -> Says {
    let (mut names, mut ids, mut i): (Vec<String>, Vec<u32>, usize) = (vec![], vec![], 0);
    let unsure = || Ask(format!("it ends a program ({})", p));
    while i < rest.len() {
        let w = rest[i].as_str();
        i += 1;
        let next = rest.get(i).map(String::as_str).unwrap_or("");
        match w {
            _ if w.contains('>') => i += w.ends_with('>') as usize,
            "/im" | "-im" | "-name" | "-processname" => {
                names.extend(next.split(',').map(String::from));
                i += 1;
            }
            "/pid" | "-pid" | "-id" => {
                for x in next.split(',') {
                    let Ok(n) = x.parse() else { return unsure() };
                    ids.push(n);
                }
                i += 1;
            }
            "-erroraction" | "-ea" => i += 1,
            "/f" | "/t" | "-f" | "-t" | "-force" | "-9" | "-passthru" => {}
            _ if w.starts_with(['-', '/']) => return unsure(),
            _ => match w.parse() {
                Ok(n) => ids.push(n),
                Err(_) => names.push(w.to_string()),
            },
        }
    }
    // (by a piece of the name, or by the words a program was started with)
    if matches!(p, "pkill" | "killall") && rest.iter().any(|w| w.starts_with("-f") || w.starts_with("--")) {
        return unsure();
    }
    // (pkill takes a pattern)
    if p == "pkill" && names.iter().any(|n| !n.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')) {
        return unsure();
    }
    if (names.is_empty() && ids.is_empty()) || names.iter().any(|n| n.is_empty() || n.contains(['*', '?', '$', '%'])) {
        return unsure();
    }
    for (pid, name) in crate::util::programs() {
        let low = name.to_lowercase();
        let bare = low.trim_end_matches(".exe");
        if (ids.contains(&pid) || names.iter().any(|n| n.trim_end_matches(".exe") == bare || (p == "pkill" && bare.contains(n.as_str())))) && !place_of(pid).is_some_and(|at| within(Path::new(&at), h.own)) {
            return Ask(format!("it ends a program that does not come from this folder ({})", one_line(&name, 40)));
        }
    }
    Go
}
use crate::os::place_of;
/// it starts something in a window of its own: a file of this folder, a page of this PC, or a language that runs one
fn starts(rest: &[String], h: &Here) -> Says {
    let what = rest.iter().position(|w| w == "-filepath").and_then(|i| rest.get(i + 1)).or_else(|| rest.iter().find(|w| !w.starts_with('-') && !(w.starts_with('/') && w.len() <= 5))).map(String::as_str).unwrap_or("");
    let more = rest.iter().any(|w| w.starts_with("-verb") || w.contains("runas") || PUBLISH.iter().take(3).any(|x| w.contains(x)));
    let ends = |l: &[&str]| l.iter().any(|e| what.ends_with(e));
    let own = !what.is_empty() && !what.contains(['$', '%', '*']) && !off_pc(Path::new(what)) && !ends(&[".lnk", ".url", ".reg", ".msi", ".msix", ".desktop", ".appimage", ".deb", ".rpm"]) && {
        let f = h.at.join(what);
        f.exists() && within(&f, h.own)
    };
    let tongue = ["node", "python", "python3", "pythonw", "py", "cargo", "java", "dotnet", "npm", "npx"].contains(&prog(what)) && !what.contains(['/', '\\']);
    // (what a language gets to run is read like a command of its own)
    let args = rest.iter().position(|w| w == what).map_or(rest.len(), |i| i + 1);
    let fine = !tongue || !(rest[args..].iter().any(|w| w.split([',', ' ']).any(|w| matches!(w, "-c" | "-e" | "--eval" | "-p"))) || matches!(says(prog(what), &rest[args..], &rest[args..], h), Ask(_)));
    if !more && fine && (own || tongue || (what.starts_with("http") && loopback(what))) { Go } else { ask("it starts a program (start)") }
}
fn adb(rest: &[String]) -> Says {
    let at = |w: &str| rest.iter().position(|x| x == w).and_then(|i| rest.get(i + 1));
    let emulator = at("-s").map_or(rest.first().is_some_and(|w| w == "-e"), |s| s.starts_with("emulator-"));
    if emulator || matches!(rest.first().map(String::as_str), None | Some("devices" | "version" | "start-server" | "help" | "--version")) { Go } else { ask("it works with a phone or another device (adb)") }
}
fn docker(p: &str, rest: &[String]) -> Says {
    const LOOKS: [&str; 14] = ["ps", "images", "logs", "inspect", "version", "info", "stats", "top", "port", "diff", "history", "ls", "list", "config"];
    let said: Vec<&str> = rest.iter().map(String::as_str).filter(|w| !w.starts_with('-')).collect();
    let of = |i: usize| said.get(i).is_some_and(|w| LOOKS.contains(w));
    let group = matches!(said.first(), Some(&"compose" | &"container" | &"image" | &"volume" | &"network" | &"system"));
    if said.is_empty() || of(0) || (group && of(1)) { Go } else { Ask(format!("it works with containers ({})", p)) }
}

// ---------------------------------------------------------------- the same words, written plainly
fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
/// A word that the command itself gives a value (`OUT=build; rm -rf $OUT`, `$url = "https://..."`) is read as that value: set once,
/// by a plain text, and no word that Windows or a shell knows. Everything else still asks as a word that cannot be told
pub fn literal(cmd: &str) -> String {
    let mut sets: Vec<(String, String)> = vec![];
    let mut fresh = true;
    let mut quote: Option<char> = None;
    let mut i = 0;
    while let Some(c) = cmd[i..].chars().next() {
        if let Some(q) = quote {
            quote = (c != q).then_some(q);
            i += c.len_utf8();
            continue;
        }
        if fresh && !c.is_whitespace() {
            fresh = false;
            let s = cmd[i..].strip_prefix("export ").unwrap_or(&cmd[i..]);
            let dollar = s.starts_with('$');
            let n = &s[dollar as usize..];
            let name = &n[..n.find(|c| !name_char(c)).unwrap_or(n.len())];
            let behind = &n[name.len()..];
            let value = if dollar { behind.trim_start_matches(' ').strip_prefix('=').map(|v| v.trim_start_matches(' ')) } else { behind.strip_prefix('=') };
            if let Some(v) = value.filter(|_| !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit())) {
                let q = v.chars().next().filter(|c| matches!(c, '"' | '\''));
                let body = &v[q.map_or(0, |_| 1)..];
                let end = match q {
                    Some(q) => body.find(q),
                    None => Some(body.find(|c: char| c.is_whitespace() || ";&|)".contains(c)).unwrap_or(body.len())),
                };
                let whole = end.filter(|e| q.is_none() || !body[e + 1..].starts_with(|c: char| !c.is_whitespace() && !";&|)".contains(c)));
                // (in PowerShell a bare word behind the sign is a command)
                let val = whole.map(|e| &body[..e]).filter(|t| !(t.is_empty() || t.contains(['$', '`', '%', '(', '~', '*', '"', '\'', '\n'])) && !(dollar && q.is_none()));
                sets.push((name.to_string(), val.unwrap_or("").to_string()));
            }
        }
        fresh |= matches!(c, ';' | '&' | '|' | '\n' | '(' | '{');
        if matches!(c, '"' | '\'') {
            quote = Some(c);
        }
        i += c.len_utf8();
    }
    let low = cmd.to_ascii_lowercase();
    let known = |n: &str| ["home", "path", "tmp", "tmpdir", "temp", "ifs", "pwd"].contains(&n) || std::env::vars().any(|(k, _)| k.eq_ignore_ascii_case(n));
    let mut out = cmd.to_string();
    for (n, v) in &sets {
        let l = n.to_ascii_lowercase();
        let again = [format!("read {}", l), format!("for {} ", l), format!("foreach (${}", l), format!("foreach(${}", l), format!("{}+=", l), format!("{} +=", l), format!("set {}=", l)].iter().any(|w| low.contains(w.as_str()));
        if v.is_empty() || again || known(&l) || sets.iter().filter(|x| x.0.eq_ignore_ascii_case(n)).count() != 1 {
            continue;
        }
        for form in [format!("${{{}}}", n), format!("${}", n)] {
            let mut from = 0;
            while let Some(i) = out[from..].find(&form).map(|i| i + from) {
                let rest = &out[i + form.len()..];
                let set = rest.trim_start_matches(' ').strip_prefix('=').is_some_and(|r| !r.starts_with('='));
                if set || (!form.ends_with('}') && rest.starts_with(name_char)) || out[..i].ends_with('\\') {
                    from = i + form.len();
                } else {
                    out.replace_range(i..i + form.len(), v);
                    from = i + v.len();
                }
            }
        }
    }
    out
}
/// folders below the one for temporary files that belong to other models' programs
const THEIRS: [&str; 11] = ["claude", "codex", "devin", "gemini", "vabrik", "open-desk", "ssh-", "tmux-", ".x11", "dbus", "systemd-"];
/// a file or folder in the PC's folder for temporary files, which every program may use (not that folder itself)
pub fn scratch(p: &Path) -> bool {
    let t = std::env::temp_dir();
    !off_pc(p) && !p.components().any(|c| matches!(c, std::path::Component::ParentDir)) && inside(p, &t) && within(p, &t)
        && p.strip_prefix(&t).ok().and_then(|r| r.components().next()).is_none_or(|c| !THEIRS.iter().any(|x| c.as_os_str().to_string_lossy().to_lowercase().starts_with(x)))
}
/// The folder for temporary files, in the many ways to write it (/tmp, $TEMP, %TEMP%, its whole place), is read as a folder of this
/// one, so that working there does not ask. A way out of it (..) stays as it is, and asks
pub fn temp_names(cmd: &str) -> String {
    let t = std::env::temp_dir().to_string_lossy().trim_end_matches(['\\', '/']).to_string();
    let low = cmd.to_ascii_lowercase();
    // (Windows and PowerShell do not tell capitals from small letters, a folder of Linux does)
    let seen = if cfg!(windows) { &low } else { cmd };
    let mut forms: Vec<String> = vec!["/tmp".into()];
    if cfg!(windows) {
        let (b, f) = (t.replace('/', "\\"), t.replace('\\', "/"));
        let sh = if t.as_bytes().get(1) == Some(&b':') { format!("/{}{}", &f[..1], &f[2..]) } else { f.clone() };
        forms.extend([b.to_ascii_lowercase(), f.to_ascii_lowercase(), sh.to_ascii_lowercase()]);
    } else {
        forms.push(t.clone());
    }
    let mut exact: Vec<String> = vec![];
    for v in ["temp", "tmp", "tmpdir"] {
        if !low.contains(&format!("{}=", v)) && !low.contains(&format!("{} =", v)) {
            if cfg!(windows) {
                forms.extend([format!("$env:{}", v), format!("${{env:{}}}", v), format!("%{}%", v)]);
            }
            // (bash tells capitals from small letters, and a name that nothing sets is nothing there: `$temp/c/Users/x` is /c/Users/x)
            let n = v.to_ascii_uppercase();
            if std::env::var(&n).is_ok_and(|v| cfg!(windows) || v.trim_end_matches('/') == t || v.trim_end_matches('/') == "/tmp") {
                exact.extend([format!("${{{}}}", n), format!("${}", n)]);
            }
        }
    }
    let mut out = String::new();
    let mut i = 0;
    while let Some(c) = cmd[i..].chars().next() {
        let begins = out.chars().next_back().is_none_or(|c| c.is_whitespace() || "\"'=:(>|;&,`{".contains(c));
        let hit = if begins { forms.iter().filter(|x| seen[i..].starts_with(x.as_str())).chain(exact.iter().filter(|x| cmd[i..].starts_with(x.as_str()))).map(String::len).max() } else { None };
        if let Some(n) = hit {
            let rest = &low[i + n..];
            let path = &rest[..rest.find(|c: char| c.is_whitespace() || "\"';&|)<>,`".contains(c)).unwrap_or(rest.len())];
            let first = path.trim_start_matches(['/', '\\']);
            let ok = (path.is_empty() || path.starts_with(['/', '\\'])) && !path.split(['/', '\\']).any(|s| s == "..") && !path.contains(['$', '%']) && !THEIRS.iter().any(|x| first.starts_with(x));
            if ok {
                out.push_str(SCRATCH);
                i += n;
                continue;
            }
        }
        out.push(c);
        i += c.len_utf8();
    }
    out
}
/// `taskkill //F //IM a.exe`: in Git Bash two strokes are one, before a letter or a few that are no place
pub fn one_stroke(cmd: &str) -> String {
    const TAKES: [&str; 13] = ["taskkill", "tasklist", "cmd", "findstr", "where", "xcopy", "robocopy", "timeout", "sort", "msbuild", "start", "attrib", "tree"];
    if cfg!(unix) || !crate::rules::words(cmd).iter().any(|w| TAKES.contains(&prog(w))) {
        return cmd.into();
    }
    cmd.split_inclusive(char::is_whitespace)
        .map(|w| {
            let n = w.trim_end();
            let flag = n.strip_prefix("//").is_some_and(|r| (1..=6).contains(&r.len()) && r.chars().all(|c| c.is_ascii_alphabetic()));
            if flag { w[1..].to_string() } else { w.to_string() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_the_command_sets_is_read_as_its_value() {
        for (cmd, want) in [
            ("OUT=build; rm -rf $OUT", "OUT=build; rm -rf build"),
            ("export DIR=\"a b\" && ls \"$DIR/x\"", "export DIR=\"a b\" && ls \"a b/x\""),
            ("$url = 'https://x.example/a.zip'; iwr $url -OutFile a.zip", "$url = 'https://x.example/a.zip'; iwr https://x.example/a.zip -OutFile a.zip"),
            ("A=1; echo ${A}b $AB", "A=1; echo 1b $AB"),
            // set twice, from a command, in a loop, or a word the PC knows
            ("A=x; A=y; rm $A", "A=x; A=y; rm $A"),
            ("A=$(cat x); rm $A", "A=$(cat x); rm $A"),
            ("A=x; for A in *; do rm $A; done", "A=x; for A in *; do rm $A; done"),
            ("HOME=/x; ls $HOME", "HOME=/x; ls $HOME"),
            ("$x = git status; $x", "$x = git status; $x"),
        ] {
            assert_eq!(literal(cmd), want);
        }
    }
    #[test]
    fn the_folder_for_temporary_files_has_many_names() {
        let t = std::env::temp_dir().to_string_lossy().trim_end_matches('\\').to_string();
        assert_eq!(temp_names("ls /tmp/x > /tmp/y"), "ls od-scratch/x > od-scratch/y");
        if cfg!(unix) {
            assert_eq!(temp_names("ls /TMP/x"), "ls /TMP/x");
        }
        for (cmd, want) in if cfg!(unix) { vec![] } else { vec![
            ("cat \"$TEMP/a.txt\" %TEMP%\\b $env:TEMP\\c".into(), "cat \"od-scratch/a.txt\" od-scratch\\b od-scratch\\c"),
            (format!("type {}\\a.txt", t), "type od-scratch\\a.txt"),
            (format!("type {}/a.txt", t.replace('\\', "/")), "type od-scratch/a.txt"),
        ] } {
            assert_eq!(temp_names(&cmd), want);
        }
        for cmd in ["cat /tmp/../Users/x", "cat /tmp/claude/x", "ls /tmpx", "ls a/tmp", "TEMP=/c/x; ls $TEMP/a", "echo $TEMPO", "cat $temp/c/Users/x", "cat ${tmp}/c/x", "cat $tmpdir/c/x"] {
            assert_eq!(temp_names(cmd), cmd);
        }
        if cfg!(windows) {
            assert_eq!(one_stroke("taskkill //F //IM a.exe && ls //server/share"), "taskkill /F /IM a.exe && ls //server/share");
        }
        assert_eq!(one_stroke("ls //server"), "ls //server");
    }
    #[test]
    fn who_an_address_is() {
        for w in ["http://localhost:3000/x", "http://127.0.0.1/", "localhost:80", "http://[::1]:8/x", "http://a.localhost"] {
            assert!(loopback(w), "{}", w);
        }
        for w in ["http://127.0.0.1.evil.example/", "http://localhost.evil.example", "http://localhost@evil.example/", "https://x.example/localhost", "http://0.0.0.0"] {
            assert!(!loopback(w), "{}", w);
        }
        for w in ["http://10.20.0.2/", "http://10.0.0.1:80", "http://nas/x", "http://printer.local", "http://3232235521/", "http://0x7f.1/", "http://a\\b/", "http://100.64.0.1", "http://[fe80::1]/"] {
            assert!(near(w), "{}", w);
        }
        for w in ["https://github.com/x", "api.github.com", "http://1.1.1.1/", "https://a.b-c.example:8443/x?y"] {
            assert!(!near(w) && !loopback(w), "{}", w);
        }
    }
}
