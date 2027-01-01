// What a command does, in at most five words: "Installing the packages" while it runs, "Installed the packages" after (the owner,
// 28 Dec 2026: "instead of generic 'ran a command', could there be a way to summarize what is actually happening in 5 or less words").
// The words are the model's own where it gives some (Claude does with every command; Vabrik's own command tools ask for them, "what"),
// or are worked out here from the command. They are a caption and nothing else: a card shows the command itself, and no rule reads them.
use serde_json::Value;

/// what a call says about itself, or what its command looks like; without its end mark, and in at most five words. Empty: nobody can tell
pub fn says(args: &Value) -> String {
    let given = ["what", "description", "toolSummary"].iter().find_map(|k| args.get(*k).and_then(Value::as_str)).map(five).filter(|t| !t.is_empty());
    let cmd = ["command", "CommandLine", "commandLine", "cmd", "Command"].iter().find_map(|k| args.get(*k).and_then(Value::as_str)).unwrap_or("");
    given.unwrap_or_else(|| Some(guess(cmd)).filter(|g| g.0 > 0).map(|g| g.1).unwrap_or_default())
}
/// how much a command changes: of several, the weightiest one gives the line its words
pub fn weight(cmd: &str) -> u8 {
    guess(cmd).0
}

fn five(t: &str) -> String {
    let t = t.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").trim_end_matches(['.', '\u{2026}', ':', ';']).trim();
    let w: Vec<&str> = t.split_whitespace().collect();
    let cut = |n: usize| w[..n].join(" ").trim_end_matches([',', ';', ':']).to_string();
    let t = if w.len() <= 5 {
        cut(w.len())
    } else {
        // (cut where a thought ends, so that it does not stop in the middle of one)
        const ON: [&str; 21] = ["and", "or", "to", "with", "for", "in", "on", "from", "using", "by", "after", "before", "so", "that", "into", "via", "of", "if", "at", "then", "without"];
        match (2..=5).rev().find(|n| ON.contains(&w[*n].to_lowercase().as_str())) {
            Some(n) => cut(n),
            None => format!("{}\u{2026}", cut(5)),
        }
    };
    if t.chars().count() > 48 { format!("{}\u{2026}", t.chars().take(47).collect::<String>().trim_end()) } else { capital(&t) }
}
fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|x| x.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

// ---------------------------------------------------------------- the same words for now and for afterwards
/// verbs that do not follow the rule: as it is told, now, afterwards
const ODD: [(&str, &str, &str); 44] = [
    ("run", "running", "ran"), ("rerun", "rerunning", "reran"), ("build", "building", "built"), ("rebuild", "rebuilding", "rebuilt"), ("find", "finding", "found"),
    ("get", "getting", "got"), ("set", "setting", "set"), ("reset", "resetting", "reset"), ("put", "putting", "put"), ("cut", "cutting", "cut"), ("split", "splitting", "split"),
    ("read", "reading", "read"), ("write", "writing", "wrote"), ("rewrite", "rewriting", "rewrote"), ("make", "making", "made"), ("take", "taking", "took"), ("send", "sending", "sent"),
    ("see", "seeing", "saw"), ("stop", "stopping", "stopped"), ("strip", "stripping", "stripped"), ("zip", "zipping", "zipped"), ("unzip", "unzipping", "unzipped"),
    ("drop", "dropping", "dropped"), ("trim", "trimming", "trimmed"), ("map", "mapping", "mapped"), ("log", "logging", "logged"), ("tag", "tagging", "tagged"), ("plan", "planning", "planned"),
    ("commit", "committing", "committed"), ("format", "formatting", "formatted"), ("begin", "beginning", "began"), ("keep", "keeping", "kept"), ("give", "giving", "gave"),
    ("bring", "bringing", "brought"), ("draw", "drawing", "drew"), ("hide", "hiding", "hid"), ("sync", "syncing", "synced"), ("tell", "telling", "told"), ("undo", "undoing", "undid"),
    ("scan", "scanning", "scanned"), ("swap", "swapping", "swapped"), ("wrap", "wrapping", "wrapped"), ("grep", "grepping", "grepped"), ("shut", "shutting", "shut"),
];
/// ... and those that do
const EVEN: &str = " add analyze apply archive ask benchmark calculate call change check clean clear clone close collect combine compare compile compress compute configure confirm connect \
convert copy count create decode delete deploy describe detect determine diff display download dump edit enable disable encode end ensure evaluate examine execute explore export extract fetch fill \
filter finish fix generate identify initialize inspect install kill launch link lint list load locate look measure merge monitor mount move open optimize pack parse patch play prepare preview print probe \
process profile publish pull push query record reload remove rename render repair replace request resize resolve restart restore retry review sample save scaffold search serve show sort stage start \
stash summarize switch test time touch train transform try turn uninstall unpack update upgrade upload use validate verify view wait watch ";

/// a verb as it is told ("install"), now and afterwards; whatever form of it came in
fn verb(w: &str) -> Option<(String, String, String)> {
    let w = w.to_lowercase();
    let s = |v: &str| if v.ends_with(['s', 'x', 'h']) { format!("{}es", v) } else if ends_ny(v) { format!("{}ies", &v[..v.len() - 1]) } else { format!("{}s", v) };
    let fits = |v: &str, ing: &str, ed: &str| w == v || w == ing || w == ed || w == s(v);
    if let Some((v, ing, ed)) = ODD.iter().find(|(v, ing, ed)| fits(v, ing, ed)) {
        return Some((v.to_string(), ing.to_string(), ed.to_string()));
    }
    EVEN.split_whitespace().find_map(|v| {
        let stem = v.strip_suffix('e').filter(|x| !x.ends_with('e')).unwrap_or(v);
        let ing = format!("{}ing", stem);
        let ed = if v.ends_with('e') { format!("{}d", v) } else if ends_ny(v) { format!("{}ied", &v[..v.len() - 1]) } else { format!("{}ed", v) };
        fits(v, &ing, &ed).then(|| (v.to_string(), ing, ed))
    })
}
/// ends with a y that turns into "ie": copy, not play
fn ends_ny(v: &str) -> bool {
    v.ends_with('y') && !v[..v.len() - 1].ends_with(['a', 'e', 'o', 'u'])
}
/// "Install the packages and run the tests": now or afterwards. What does not begin with a verb we know stays as it is
pub fn told(t: &str, now: bool) -> String {
    let mut out: Vec<String> = vec![];
    let mut open = true;
    for (i, w) in t.split_whitespace().enumerate() {
        let known = if open { verb(w) } else { None };
        if i == 0 && known.is_none() {
            return t.to_string();
        }
        open = matches!(w, "and" | "then" | "&");
        out.push(match known {
            Some((_, ing, ed)) => if now { ing } else { ed },
            None => w.to_string(),
        });
    }
    capital(&out.join(" "))
}

// ---------------------------------------------------------------- a command nobody said anything about
/// (how much it changes, what it does). Of several in a row the one that changes the most counts, so a line never says "listed" where
/// something was deleted
fn guess(cmd: &str) -> (u8, String) {
    let mut best = (0, "Run a command".to_string());
    for part in parts(cmd) {
        let g = one(&part);
        if g.0 > best.0 {
            best = g;
        }
    }
    best
}
/// the commands of a line, each in its words, without quotes
pub(crate) fn parts(cmd: &str) -> Vec<Vec<String>> {
    let (mut all, mut words, mut w, mut quote, mut any) = (vec![], vec![], String::new(), None, false);
    let mut chars = cmd.chars().take(4000).peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => w.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() || matches!(c, ';' | '|' | '&') => {
                if !w.is_empty() || any {
                    words.push(std::mem::take(&mut w));
                    any = false;
                }
                // (2>&1 is no end)
                if matches!(c, ';' | '|' | '\n') || c == '&' && !words.last().is_some_and(|x: &String| x.ends_with('>')) {
                    all.push(std::mem::take(&mut words));
                }
            }
            (None, c) => w.push(c),
        }
    }
    if !w.is_empty() || any {
        words.push(w);
    }
    all.push(words);
    all.retain(|l| !l.is_empty());
    all
}
fn name(p: &str) -> &str {
    p.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(p)
}
/// one command: 1 looks, 2 runs something, 3 builds or tests, 4 brings something here or changes files, 5 sends, 6 deletes
pub(crate) fn one(l: &[String]) -> (u8, String) {
    let say = |n: u8, t: &str| (n, t.to_string());
    // (A=b in front, and programs that only start another one)
    let l: Vec<&str> = l.iter().map(String::as_str).skip_while(|w| matches!(*w, "sudo" | "time" | "env" | "nohup" | "exec" | "command" | "then" | "do" | "else") || w.split_once('=').is_some_and(|(a, _)| !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))).collect();
    let Some(first) = l.first() else { return say(0, "") };
    let prog = name(first).to_lowercase();
    let prog = [".exe", ".cmd", ".bat"].iter().find_map(|e| prog.strip_suffix(e)).unwrap_or(&prog).to_string();
    let rest = &l[1..];
    let has = |f: &str| rest.contains(&f);
    let plain: Vec<&str> = rest.iter().copied().filter(|w| !w.starts_with('-') && !w.contains('>') && !w.is_empty()).collect();
    let sub = plain.first().copied().unwrap_or("");
    // which version it is, and nothing else. (With more words behind it the version is one of those: "cargo install x --version 1.2")
    let short = matches!(rest, ["-v" | "-V"]) && matches!(prog.as_str(), "npm" | "pnpm" | "yarn" | "bun" | "npx" | "cargo" | "rustc" | "go" | "gradle" | "gradlew" | "mvn" | "make" | "cmake" | "gcc" | "g++" | "clang" | "clang++" | "tsc" | "eslint" | "docker" | "pip" | "pip3" | "uv" | "ruby" | "php");
    if short || rest == ["version"] || plain.len() < 2 && has("--version") {
        return (1, format!("Check the version of {}", prog));
    }
    // a thing with its name, when it is one and has a short one
    let thing = |l: &[&str], many: &str| match l {
        [x] if !name(x).contains(['*', '$', '`', '(', '{']) && name(x).chars().count() <= 28 => name(x).to_string(),
        _ => many.to_string(),
    };
    let tests = || say(3, "Run the tests");
    let build = || say(3, "Build the project");
    let script = |w: &str| match w {
        "test" | "tests" | "t" => tests(),
        "build" => build(),
        "dev" | "start" | "serve" => say(2, "Start the project"),
        "lint" | "check" | "typecheck" => say(3, "Check the code"),
        "format" | "fmt" => say(4, "Format the code"),
        w => (2, format!("Run {}", thing(&[w], "a script"))),
    };
    match prog.as_str() {
        "cd" | "pushd" | "popd" | "set" | "export" | "source" | "." | "echo" | "printf" | "true" | "chcp" | "for" | "if" | "while" | "done" | "fi" | "test" | "[" => say(0, ""),
        "npm" | "pnpm" | "yarn" | "bun" => match sub {
            // (nothing behind its name: only yarn installs then)
            "" if prog != "yarn" || has("--help") || has("-h") => say(1, "Look at the packages"),
            "install" | "i" | "ci" | "add" | "" => (4, format!("Install {}", thing(plain.get(1..).unwrap_or(&[]), "the packages"))),
            "uninstall" | "remove" | "rm" => (6, format!("Remove {}", thing(plain.get(1..).unwrap_or(&[]), "packages"))),
            "publish" => say(5, "Publish the package"),
            "run" | "run-script" | "exec" => script(plain.get(1).copied().unwrap_or("a script")),
            w => script(w),
        },
        "npx" | "bunx" | "pnpx" | "uvx" => match sub { "jest" | "vitest" | "mocha" => tests(), "tsc" | "eslint" => say(3, "Check the code"), w => (2, format!("Run {}", thing(&[w], "a tool"))) },
        "pip" | "pip3" | "uv" | "poetry" | "winget" | "choco" | "scoop" | "apt" | "apt-get" | "brew" | "gem" => match sub {
            "install" | "add" | "sync" | "upgrade" => (4, format!("Install {}", thing(plain.get(1..).unwrap_or(&[]), "the packages"))),
            "pip" if plain.get(1) == Some(&"install") => say(4, "Install the packages"),
            "uninstall" | "remove" => (6, format!("Remove {}", thing(plain.get(1..).unwrap_or(&[]), "packages"))),
            "run" => (2, format!("Run {}", thing(plain.get(1..2).unwrap_or(&[]), "a script"))),
            _ => say(1, "Look at the packages"),
        },
        "cargo" | "dotnet" | "go" | "gradle" | "gradlew" | "mvn" | "make" | "nmake" | "cmake" | "msbuild" | "ninja" | "swift" | "just" => match sub {
            "test" | "tests" | "check" if sub != "check" || prog == "make" || prog.starts_with("gradle") => tests(),
            "check" | "clippy" | "vet" => say(3, "Check the code"),
            "fmt" | "format" => say(4, "Format the code"),
            "run" => say(2, "Run the project"),
            "clean" => say(6, "Delete the built files"),
            "publish" => say(5, "Publish the package"),
            "add" | "install" | "get" | "restore" => say(4, "Install the packages"),
            "new" | "init" => say(4, "Create a project"),
            // (a makefile has names of its own)
            "tree" | "metadata" | "env" | "list" | "search" | "info" if !matches!(prog.as_str(), "make" | "nmake" | "ninja" | "just") => say(1, "Look at the project"),
            _ => build(),
        },
        "rustc" | "gcc" | "g++" | "clang" | "clang++" | "cl" | "javac" | "tsc" => build(),
        "pytest" | "jest" | "vitest" | "ctest" | "nosetests" | "tox" | "mocha" => tests(),
        "eslint" | "ruff" | "flake8" | "mypy" | "pylint" | "shellcheck" => say(3, "Check the code"),
        "prettier" | "black" | "rustfmt" => say(4, "Format the code"),
        "python" | "python3" | "py" | "node" | "deno" | "ruby" | "perl" | "php" | "bash" | "sh" | "zsh" | "powershell" | "pwsh" | "cmd" | "lua" | "java" => match rest.iter().position(|w| *w == "-m") {
            Some(n) => match rest.get(n + 1).copied().unwrap_or("") {
                "pytest" | "unittest" => tests(),
                "pip" => say(4, "Install the packages"),
                "http.server" => say(2, "Start a web server"),
                m => (2, format!("Run {}", thing(&[m], "a script"))),
            },
            None => match plain.iter().find(|w| w.contains('.') && !w.contains([' ', '(', ';', '$'])) {
                Some(f) if !has("-c") && !has("-e") => (2, format!("Run {}", thing(&[f], "a script"))),
                _ if has("--version") || has("-V") || has("-v") => (1, format!("Check the version of {}", prog)),
                _ => say(2, "Run a short script"),
            },
        },
        "git" => match plain.iter().find(|w| !w.contains(['\\', '/', '='])).copied().unwrap_or("") {
            "status" | "diff" => say(1, "Look at the changes"),
            "log" | "show" | "blame" | "reflog" => say(1, "Look at the history"),
            "add" | "commit" => say(4, "Commit the changes"),
            "push" => say(5, "Push the changes"),
            "pull" | "fetch" => say(4, "Fetch the newest changes"),
            "clone" => say(4, "Clone a repository"),
            "init" => say(4, "Create a repository"),
            "checkout" | "switch" | "branch" | "worktree" => say(4, "Switch the branch"),
            "merge" | "rebase" | "cherry-pick" => say(4, "Merge the changes"),
            "reset" | "clean" | "restore" | "revert" => say(6, "Undo changes"),
            "stash" => say(4, "Stash the changes"),
            _ => say(1, "Look at the repository"),
        },
        "gh" => match (sub, plain.get(1).copied().unwrap_or("")) {
            ("pr" | "release" | "issue" | "repo", "create" | "edit" | "merge" | "comment" | "delete" | "upload") => say(5, "Change something on GitHub"),
            _ => say(1, "Look at GitHub"),
        },
        "ls" | "dir" | "tree" | "fd" | "get-childitem" => say(1, "List the files"),
        "find" if has("-delete") => say(6, "Delete files"),
        "find" | "where" | "which" | "locate" => say(1, "Find files"),
        "cat" | "head" | "tail" | "type" | "less" | "more" | "get-content" | "bat" => (1, format!("Read {}", thing(&plain.iter().copied().filter(|w| !w.chars().all(|c| c.is_ascii_digit())).collect::<Vec<_>>(), "files"))),
        "sed" if !rest.iter().any(|w| w.starts_with("-i")) => say(1, "Read files"),
        "sed" => say(4, "Edit files"),
        "grep" | "rg" | "findstr" | "select-string" | "ag" | "awk" | "jq" => say(1, "Search the files"),
        "wc" | "du" | "df" | "stat" | "file" | "sha256sum" | "md5sum" | "certutil" => say(1, "Measure files"),
        "sort" | "uniq" | "cut" | "tr" | "xargs" | "tee" | "column" | "nl" => say(0, ""),
        "mkdir" | "md" | "touch" | "new-item" => say(4, if prog == "touch" { "Create a file" } else { "Create a folder" }),
        "rm" | "del" | "erase" | "rmdir" | "rd" | "remove-item" | "unlink" => (6, format!("Delete {}", thing(&plain, "files"))),
        "cp" | "copy" | "xcopy" | "robocopy" | "copy-item" | "rsync" => say(4, "Copy files"),
        "mv" | "move" | "ren" | "rename" | "move-item" => say(4, "Move files"),
        "chmod" | "chown" | "attrib" | "icacls" => say(4, "Change the file permissions"),
        "curl" | "wget" | "invoke-webrequest" | "iwr" | "aria2c" => {
            let into = rest.iter().position(|w| matches!(*w, "-o" | "--output" | "-OutFile")).and_then(|n| rest.get(n + 1)).copied();
            // (what it asks of the other side: anything but looking changes something there)
            let way = rest.iter().position(|w| matches!(*w, "-X" | "--request" | "-Method")).and_then(|n| rest.get(n + 1)).copied().or_else(|| rest.iter().find_map(|w| w.strip_prefix("-X").or(w.strip_prefix("--request="))).filter(|w| !w.is_empty())).unwrap_or("GET");
            let sends = !matches!(way.to_ascii_uppercase().as_str(), "GET" | "HEAD") || rest.iter().any(|w| matches!(*w, "-d" | "--data" | "-F" | "--form" | "-T" | "--upload-file" | "--json") || w.starts_with("--data"));
            let link = plain.iter().find(|w| w.contains("://")).copied().unwrap_or("");
            match (sends, into) {
                (true, _) => say(5, "Send a web request"),
                (_, Some("/dev/null" | "NUL")) => say(1, "Check a web address"),
                (_, Some(f)) => (4, format!("Download {}", thing(&[f], "a file"))),
                _ if has("-O") || matches!(prog.as_str(), "wget" | "aria2c") => (4, format!("Download {}", thing(&[link.split(['?', '#']).next().unwrap_or("")], "a file"))),
                _ => say(1, "Open a web address"),
            }
        }
        "tar" | "unzip" | "7z" | "expand-archive" | "gunzip" if prog != "tar" || rest.first().is_some_and(|w| w.contains('x')) => say(4, "Unpack an archive"),
        "tar" | "zip" | "gzip" | "compress-archive" => say(4, "Pack an archive"),
        "ffmpeg" | "magick" | "convert" | "pandoc" => say(4, "Convert a file"),
        "ffprobe" | "identify" => say(1, "Inspect a file"),
        "docker" | "podman" => match sub { "build" => say(3, "Build a container"), "run" | "start" | "compose" => say(2, "Start a container"), "rm" | "rmi" | "prune" | "system" => say(6, "Delete containers"), _ => say(1, "Look at the containers") },
        "kill" | "taskkill" | "pkill" | "stop-process" => say(4, "Stop a program"),
        "ps" | "tasklist" | "get-process" | "netstat" => say(1, "Look at running programs"),
        "sleep" | "timeout" | "start-sleep" if sub.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 's' | 'm')) => say(1, "Wait"),
        "vabrik-wait" => say(1, "Wait for the command"),
        "ssh" | "scp" | "sftp" => say(5, "Connect to another computer"),
        "psql" | "sqlite3" | "mysql" | "mongosh" | "redis-cli" => say(2, "Query the database"),
        p if p.len() <= 28 && p.chars().next().is_some_and(char::is_alphanumeric) && p.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+')) => (2, format!("Run {}", name(first))),
        _ => say(0, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn now_and_afterwards() {
        for (t, now, then) in [
            ("Install package dependencies", "Installing package dependencies", "Installed package dependencies"),
            ("Run the tests", "Running the tests", "Ran the tests"),
            ("Build and run the tests", "Building and running the tests", "Built and ran the tests"),
            ("copies the logos", "Copying the logos", "Copied the logos"),
            ("Display the table", "Displaying the table", "Displayed the table"),
            ("Creating a folder", "Creating a folder", "Created a folder"),
            ("Try another port", "Trying another port", "Tried another port"),
            ("See who listens", "Seeing who listens", "Saw who listens"),
            // (no verb we know, or another language: as it was said)
            ("Pakete installieren", "Pakete installieren", "Pakete installieren"),
        ] {
            assert_eq!((told(t, true).as_str(), told(t, false).as_str()), (now, then), "{}", t);
        }
        // every verb of the list comes back from each of its forms
        for v in EVEN.split_whitespace().chain(ODD.iter().map(|x| x.0)) {
            let (a, ing, ed) = verb(v).unwrap();
            assert!(a == v && verb(&ing).unwrap().0 == v && verb(&ed).is_some(), "{} {} {}", v, ing, ed);
        }
    }
    #[test]
    fn five_words_at_most() {
        for (t, want) in [
            ("Find and delete all .tmp files recursively.", "Find and delete all .tmp\u{2026}"),
            ("Discard all local changes and match remote main", "Discard all local changes"),
            ("Show the last lines of the log", "Show the last lines"),
            ("install the packages", "Install the packages"),
            ("", ""),
        ] {
            assert_eq!(five(t), want);
        }
        assert_eq!(says(&json!({"command": "x", "what": "Look for the port in use on this PC"})), "Look for the port");
    }
    #[test]
    fn a_command_nobody_described() {
        for (c, want) in [
            ("npm install", "Install the packages"),
            ("npm install --save-dev sass", "Install sass"),
            ("cd shop && npm run build 2>&1 | tail -20", "Build the project"),
            ("cargo test --release", "Run the tests"),
            ("cargo check", "Check the code"),
            ("py -3 -X utf8 tools/make_icons.py --all", "Run make_icons.py"),
            ("python -c \"print(1); import os\"", "Run a short script"),
            ("git status --short", "Look at the changes"),
            ("git -C D:/shop log --oneline", "Look at the history"),
            ("git add -A && git commit -m \"a; rm -rf b\"", "Commit the changes"),
            ("git push origin main", "Push the changes"),
            ("ls -la; rm -rf build", "Delete build"),
            ("rm a.txt b.txt", "Delete files"),
            ("curl -L -o model.gguf https://a.example/x?y=1", "Download model.gguf"),
            ("wget https://a.example/files/a.zip", "Download a.zip"),
            ("curl -s https://a.example/health", "Open a web address"),
            ("curl -d @a.json https://a.example/in", "Send a web request"),
            ("curl -X DELETE https://a.example/in/7", "Send a web request"),
            ("curl -XPOST https://a.example/in", "Send a web request"),
            ("curl -X GET https://a.example/in", "Open a web address"),
            ("npm --version", "Check the version of npm"),
            ("node -v && npm -v", "Check the version of node"),
            ("cargo --version", "Check the version of cargo"),
            ("pytest --version", "Check the version of pytest"),
            ("go version", "Check the version of go"),
            ("pytest -v", "Run the tests"),
            ("cargo install ripgrep --version 14.1", "Install the packages"),
            ("npm version patch", "Run version"),
            ("npm", "Look at the packages"),
            ("yarn", "Install the packages"),
            ("go env", "Look at the project"),
            ("cargo tree", "Look at the project"),
            ("PORT=3000 node server.js", "Run server.js"),
            ("\"C:/Program Files/Tool/tool.exe\" --go", "Run tool.exe"),
            ("sleep 5; tasklist", "Wait"),
            ("vabrik-wait c1", "Wait for the command"),
            ("echo hi", "Run a command"),
            ("$X --y", "Run a command"),
            ("", "Run a command"),
        ] {
            assert_eq!(guess(c).1, want, "{}", c);
        }
        assert!(weight("ls && rm -rf x") > weight("npm install") && weight("npm install") > weight("ls"));
    }
}
