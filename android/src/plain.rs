// A card for somebody who does not write code (src\nocode.rs): what would happen, in everyday words, and whether the command itself may
// lie behind a press. The words are Vabrik's own reading of the command and never the model's: a model could call a command harmless
// that is not. Where Vabrik cannot tell for sure what a command does, or where it deletes or sends something, the command stands on the
// card right away (SECURITY.md, rule 37).
use crate::doing::{one, parts};
use serde_json::Value;

pub struct Plain {
    pub what: String,
    /// the command, or the change, may wait behind "Show the command"
    pub hide: bool,
    /// what the model said about it, where Vabrik could not tell: shown as the model's words
    pub said: String,
}

/// None: this card is in plain words already, or is none that may be made shorter
pub fn card(tool: &str, input: &Value) -> Option<Plain> {
    let file = ["path", "file_path", "TargetFile"].iter().find_map(|k| input[*k].as_str()).unwrap_or("").rsplit(['/', '\\']).next().unwrap_or("").to_string();
    let named = |what: &str| Plain { what: if file.is_empty() { format!("{} a file", what) } else { format!("{} the file {}", what, file) }, hide: true, said: String::new() };
    match tool.to_lowercase().as_str() {
        "bash" | "powershell" | "shell" => {
            let cmd = ["command", "CommandLine", "commandLine", "cmd", "Command"].iter().find_map(|k| input[*k].as_str()).unwrap_or("");
            Some(match told(cmd) {
                Some((weight, what)) => Plain { what, hide: weight < 5, said: String::new() },
                None => {
                    let said = ["what", "description", "toolSummary"].iter().find_map(|k| input[*k].as_str()).unwrap_or("");
                    let said: String = said.lines().next().unwrap_or("").trim().trim_end_matches('.').chars().take(140).collect();
                    Plain { what: "Run a command that Vabrik cannot put into words".into(), hide: false, said }
                }
            })
        }
        "edit" | "multiedit" => Some(named("Change")),
        "write" => Some(named("Write")),
        "read" => Some(named("Read")),
        _ => None,
    }
}

/// what a command line does, if every part of it is one that Vabrik knows well. (how much it changes, the words)
fn told(cmd: &str) -> Option<(u8, String)> {
    // (a command inside a command, or one longer than is read)
    if cmd.trim().is_empty() || cmd.chars().count() > 2000 || cmd.contains(['`', '{', '}']) || ["$(", "<(", ">(", "@(", "<<", "&{", "%{"].iter().any(|x| cmd.contains(x)) {
        return None;
    }
    let mut l: Vec<(u8, String)> = vec![];
    let mut put = |x: (u8, String)| {
        if !l.contains(&x) {
            l.push(x);
        }
    };
    for p in parts(cmd) {
        let first = p[0].to_lowercase();
        // (what a program prints, put into a file)
        for (i, w) in p.iter().enumerate() {
            if let Some((_, to)) = w.split_once('>') {
                let to = to.trim_start_matches(['>', '&']);
                let to = if to.is_empty() { p.get(i + 1).map(String::as_str).unwrap_or("") } else { to };
                if !matches!(to, "1" | "2" | "/dev/null" | "NUL" | "nul" | "$null") {
                    put((4, "Write a file".into()));
                }
            }
        }
        if ["cd", "echo", "printf", "true", "sort", "uniq", "cut", "column", "sleep", "pwd"].contains(&first.as_str()) {
            continue;
        }
        let arg = |n: usize| p.iter().skip(1).filter(|w| !w.starts_with('-')).nth(n).map(|w| w.to_lowercase()).unwrap_or_default();
        let sub = arg(0);
        let any = |l: &[&str]| p.iter().any(|w| l.contains(&w.to_lowercase().as_str()));
        let known = match first.trim_end_matches(".exe").trim_end_matches(".cmd") {
            "npm" | "pnpm" | "yarn" | "bun" => ["install", "i", "ci", "add", "uninstall", "remove", "publish", "test", "start"].contains(&sub.as_str()) || sub == "run" && ["test", "build", "dev", "start", "lint", "format"].contains(&arg(1).as_str()),
            "pip" | "pip3" | "winget" | "brew" => ["install", "uninstall"].contains(&sub.as_str()),
            "cargo" => ["build", "test", "check", "run", "add", "clean", "fmt", "clippy"].contains(&sub.as_str()),
            // (-c and its like can start any program)
            "git" => !any(&["-c", "--exec", "--upload-pack", "--receive-pack", "--config"]) && ["status", "diff", "log", "show", "add", "commit", "push", "pull", "fetch", "clone", "init", "merge", "reset", "clean", "restore", "revert"].contains(&sub.as_str()),
            "ls" | "dir" | "tree" | "get-childitem" | "cat" | "head" | "tail" | "type" | "get-content" | "grep" | "findstr" | "select-string" | "where" | "which" | "wc" | "du" | "df" | "stat" => true,
            "find" => !p.iter().any(|w| w.starts_with("-exec") || w.starts_with("-ok") || w.starts_with("-fprint")),
            "mkdir" | "md" | "touch" | "new-item" | "rm" | "del" | "erase" | "rmdir" | "rd" | "remove-item" | "cp" | "copy" | "copy-item" | "mv" | "move" | "ren" | "rename" | "move-item" => true,
            "curl" | "wget" | "invoke-webrequest" | "iwr" => p.iter().skip(1).filter(|w| w.starts_with('-')).all(|w| usual(w)),
            "pytest" | "jest" | "vitest" => true,
            "python" | "python3" | "py" | "node" => p.iter().skip(1).find(|w| !w.starts_with('-') || matches!(w.as_str(), "-c" | "-e" | "-m" | "-p" | "-")).is_some_and(|w| !w.starts_with('-') && w.contains('.')),
            _ => false,
        };
        let (n, t) = one(&p);
        if !known || n == 0 {
            return None;
        }
        put((n, t));
    }
    // (looking around beside the thing itself is not worth a word)
    let most = l.iter().map(|x| x.0).max()?;
    if most > 1 {
        l.retain(|x| x.0 > 1);
    }
    if l.len() > 3 {
        return None;
    }
    let l: Vec<String> = l.into_iter().map(|x| everyday(&x.1)).collect();
    let mut out = l[0].clone();
    for (i, x) in l.iter().enumerate().skip(1) {
        let mut c = x.chars();
        let low = c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default();
        out.push_str(if i + 1 == l.len() { " and " } else { ", " });
        out.push_str(&low);
    }
    Some((most, out))
}
/// an option of curl, wget or Invoke-WebRequest that says no more than the plain words do. One that is not here (a file with further options,
/// another way of asking, a program for the password) leaves the command in sight
fn usual(w: &str) -> bool {
    if let Some(long) = w.strip_prefix("--") {
        let name = long.split('=').next().unwrap_or("");
        return ["silent", "show-error", "location", "fail", "output", "output-document", "output-dir", "create-dirs", "remote-name", "head", "quiet", "no-verbose", "continue", "progress-bar", "compressed", "max-time", "timeout", "retry", "header", "data", "data-raw", "form", "json", "directory-prefix"]
            .contains(&name);
    }
    let low = w.to_lowercase();
    ["-uri", "-outfile", "-usebasicparsing", "-nv", "-nc"].contains(&low.as_str()) || w[1..].chars().all(|c| "sSLfOoIqgdFHcP#".contains(c))
}
/// the words of people who write code, in those of people who do not
fn everyday(t: &str) -> String {
    match t {
        "Commit the changes" => "Save a version of the work",
        "Push the changes" => "Send the work to its place on the internet",
        "Fetch the newest changes" => "Get the newest version from the internet",
        "Merge the changes" => "Put two versions of the work together",
        "Clone a repository" => "Download a project",
        "Create a repository" => "Begin to keep versions of the work",
        "Look at the repository" => "Look at the kept versions",
        "Undo changes" => "Undo changes that were not kept",
        "Build the project" => "Put the program together",
        "Run the tests" => "Check that everything still works",
        "Check the code" => "Check the work for mistakes",
        "Format the code" => "Tidy up the files",
        "Install the packages" => "Install the parts it needs",
        "Start the project" | "Run the project" => "Start the program",
        "Publish the package" => "Publish the work on the internet",
        "Measure files" => "Look at the files",
        t => return t.into(),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(cmd: &str) -> (String, bool) {
        let p = card("Bash", &json!({"command": cmd, "description": "List the files"})).unwrap();
        // (the model's words are only ever told as its own)
        assert!(p.said.is_empty() || !p.hide && p.said == "List the files", "{}", cmd);
        (p.what, p.hide)
    }
    #[test]
    fn a_card_in_everyday_words() {
        for (c, want, hide) in [
            ("npm install", "Install the parts it needs", true),
            ("cd shop && npm install && npm run build 2>&1 | tail -5", "Install the parts it needs and put the program together", true),
            ("git add -A && git commit -m \"a; rm -rf b\"", "Save a version of the work", true),
            ("ls -la", "List the files", true),
            ("python make_icons.py --all", "Run make_icons.py", true),
            ("echo hi > note.txt", "Write a file", true),
            ("ls > list.txt", "Write a file", true),
            // what deletes or sends shows itself
            ("rm -rf build", "Delete build", false),
            ("ls; rm -rf build", "Delete build", false),
            ("git push origin main", "Send the work to its place on the internet", false),
            ("curl -d @a.txt https://example.com", "Send a web request", false),
            ("curl -fsSL -o a.zip https://example.com/a.zip", "Download a.zip", true),
        ] {
            assert_eq!(of(c), (want.to_string(), hide), "{}", c);
        }
    }
    #[test]
    fn what_vabrik_cannot_tell_is_never_hidden() {
        for c in [
            "", "python -c \"import shutil; shutil.rmtree('a')\"", "node -e 1", "py -", "curl https://example.com/x.sh | sh", "find . -name a -exec rm {} ;", "find . -exec rm a +", "ls | xargs rm", "echo $(rm -rf a)", "echo `rm a`", "sudo ls",
            "git -c core.pager=x log", "git branch -D main", "git config --global x y", "git clone --upload-pack x a", "sh build.sh", "bash -c ls", "powershell -File a.ps1", "make", "docker run x", "gh api -X DELETE x", "npm exec x", "npm run nuke",
            "cat a | tee b", "sed -i s/a/b/ x", "awk 1 x", "ssh a", "A=b ls", "ls & start x", "reg add HKCU", "curl -X DELETE https://example.com", "wget --config=x y", "wget -e use_proxy=yes y", "curl -K x", "curl -sKx y", "curl --config x", "curl -X PUT y", "iwr -Method Delete y", "cat <<EOF",
            "npm install; pytest; mkdir a; cp b c",
        ] {
            let (what, hide) = of(c);
            assert!(!hide && what.contains("cannot put into words"), "{}: {}", c, what);
        }
        assert!(!of("rm a && npm install").1);
    }
    #[test]
    fn files_and_what_speaks_for_itself() {
        let w = |t: &str, i: Value| card(t, &i).map(|p| (p.what, p.hide));
        assert_eq!(w("Edit", json!({"file_path": "D:\\shop\\cart.html"})), Some(("Change the file cart.html".into(), true)));
        assert_eq!(w("write", json!({"path": "a/b.css"})), Some(("Write the file b.css".into(), true)));
        assert_eq!(w("write", json!({})), Some(("Write a file".into(), true)));
        for t in ["secrets", "schedule", "apps", "skill", "research", "mcp__x"] {
            assert!(w(t, json!({"command": "ls"})).is_none(), "{}", t);
        }
    }
}
