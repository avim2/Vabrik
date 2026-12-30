// Git and its bash for the programs that work with models. Pi (local models) and Claude Code run every command in bash, and
// on a PC without Git for Windows neither finds one: a local model could then run nothing at all. Vabrik brings a Git of
// its own (runtime\git); a PC that has Git keeps using that one, and only where there is none do they get ours. Windows'
// own System32\bash.exe is never taken: it opens Linux, where the project's folder and programs are other ones. So that `bash x.sh` in a
// test command or in PowerShell does not find it either, a real bash goes in front of it on everybody's PATH.
use crate::util::{exec_out, Config};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

type Env = [(String, String)];

fn var<'a>(env: &'a Env, k: &str) -> Option<&'a str> {
    env.iter().find(|(x, _)| x.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
}
fn git_on_path(env: &Env) -> Option<PathBuf> {
    var(env, "PATH").and_then(|p| std::env::split_paths(p).map(|d| d.join("git.exe")).find(|f| f.is_file()))
}
fn bash_in(root: &Path) -> Option<PathBuf> {
    Some(root.join("bin").join("bash.exe")).filter(|b| b.is_file())
}

/// the bash of the PC's own Git for Windows: where its setup puts it, or beside the git.exe on PATH
fn own(env: &Env) -> Option<PathBuf> {
    let usual = [("ProgramFiles", "Git"), ("ProgramFiles(x86)", "Git"), ("LOCALAPPDATA", r"Programs\Git")];
    if let Some(b) = usual.iter().find_map(|(k, d)| var(env, k).and_then(|p| bash_in(&Path::new(p).join(d)))) {
        return Some(b);
    }
    let git = git_on_path(env)?;
    // <Git>\cmd\git.exe, <Git>\bin\git.exe or <Git>\mingw64\bin\git.exe; one that only leads to the real one is asked
    git.ancestors().skip(2).take(2).find_map(bash_in).or_else(|| asked(&git))
}
/// `git var GIT_SHELL_PATH` says <Git>/usr/bin/sh.exe (Pi asks the same); once per git.exe
fn asked(git: &Path) -> Option<PathBuf> {
    static KNOWN: Mutex<Option<HashMap<PathBuf, Option<PathBuf>>>> = Mutex::new(None);
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    k.get_or_insert_default()
        .entry(git.into())
        .or_insert_with(|| {
            let sh = PathBuf::from(exec_out(&git.to_string_lossy(), &["var", "GIT_SHELL_PATH"], 5000).trim());
            if sh.ends_with(r"usr\bin\sh.exe") { sh.ancestors().nth(3).and_then(bash_in) } else { None }
        })
        .clone()
}

/// Vabrik's own bash, on a PC that has none of its own (None: it has). The file may be missing in a folder that was put
/// together by hand; Pi then says so, which is better than a command that runs somewhere else
pub fn lent(cfg: &Config, env: &Env) -> Option<PathBuf> {
    // (on Linux both are the system's, and everybody finds them)
    if cfg!(unix) || own(env).is_some() { None } else { Some(cfg.llm_root.join(crate::os::rel(r"runtime\git\bin\bash.exe"))) }
}

/// the bash that runs the owner's own commands (shorts.rs): the PC's, or ours
pub fn any(cfg: &Config, env: &Env) -> PathBuf {
    if cfg!(unix) { None } else { own(env) }.unwrap_or_else(|| crate::os::bash_in(&cfg.llm_root))
}

/// the first bash.exe on this PATH opens Linux (Windows' own, or its shop's), or there is none
fn no_bash(path: &str) -> bool {
    let first = std::env::split_paths(path).find(|d| d.join("bash.exe").is_file());
    first.is_none_or(|d| d.file_name().is_some_and(|n| ["system32", "sysnative", "syswow64", "windowsapps"].iter().any(|w| n.eq_ignore_ascii_case(w))))
}
/// what a child's environment needs so that it finds Git: ours at the very end of PATH if there is none, our bash for
/// Claude Code (it reads CLAUDE_CODE_GIT_BASH_PATH; a path that is not there would stop it), and a real bash at the front of PATH
/// where `bash` would open Linux
pub fn add(cfg: &Config, env: &mut Vec<(String, String)>) {
    if cfg!(unix) {
        return;
    }
    let bash = lent(cfg, env).filter(|b| b.is_file());
    let front = bash.clone().or_else(|| own(env)).and_then(|b| b.parent().map(Path::to_path_buf));
    let dir = cfg.llm_root.join(crate::os::rel(r"runtime\git\cmd"));
    if git_on_path(env).is_none() && dir.join("git.exe").is_file() {
        match env.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("PATH")) {
            Some((_, v)) => *v = format!("{};{}", v.trim_end_matches(';'), dir.display()),
            None => env.push(("PATH".into(), dir.to_string_lossy().into_owned())),
        }
    }
    if let Some(d) = front.filter(|_| no_bash(var(env, "PATH").unwrap_or(""))) {
        match env.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("PATH")) {
            Some((_, v)) => *v = format!("{};{}", d.display(), v),
            None => env.push(("PATH".into(), d.to_string_lossy().into_owned())),
        }
    }
    if let Some(b) = bash {
        env.push(("CLAUDE_CODE_GIT_BASH_PATH".into(), b.to_string_lossy().into_owned()));
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::core::SpawnOpts;
    use crate::util::{hidden, rand_hex, read_json, tests::with_vars};
    use serde_json::{json, Value};
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    fn put(p: PathBuf) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "x").unwrap();
        p
    }
    fn env(l: &[(&str, &Path)]) -> Vec<(String, String)> {
        l.iter().map(|(k, v)| (k.to_string(), v.to_string_lossy().into_owned())).collect()
    }
    fn config(t: &Path) -> Config {
        let dirs: Vec<(&str, PathBuf)> = ["STATE", "SESSIONS", "WORKSPACE", "CARDS", "AGENT_DIR"].iter().map(|k| (*k, t.join(k))).collect();
        dirs.iter().for_each(|(_, d)| std::fs::create_dir_all(d).unwrap());
        Config::load(&|k| if k == "QD_TEST" { Some("1".into()) } else { dirs.iter().find(|(d, _)| k.strip_prefix("QD_") == Some(d)).map(|(_, d)| d.to_string_lossy().into_owned()) })
    }

    #[test]
    fn a_pc_with_git_keeps_its_own_and_one_without_gets_ours() {
        let t = std::env::temp_dir().join(format!("od-git-{}", rand_hex(4)));
        let mut c = config(&t);
        c.llm_root = t.join("od");
        let ours = put(c.llm_root.join(crate::os::rel(r"runtime\git\bin\bash.exe")));
        put(c.llm_root.join(crate::os::rel(r"runtime\git\cmd\git.exe")));
        let none = t.join("none");
        let after = |e: &[(&str, &Path)]| {
            let mut v = env(e);
            add(&c, &mut v);
            (var(&v, "PATH").unwrap_or("").to_string(), var(&v, "CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from))
        };
        // Git where its setup puts it, for everybody or for one account
        put(t.join(crate::os::rel(r"pf\Git\bin\bash.exe")));
        put(t.join(crate::os::rel(r"la\Programs\Git\bin\bash.exe")));
        for e in [[("ProgramFiles", t.join("pf")), ("Path", none.clone())], [("LOCALAPPDATA", t.join("la")), ("Path", none.clone())]] {
            let e: Vec<(&str, &Path)> = e.iter().map(|(k, v)| (*k, v.as_path())).collect();
            assert_eq!((lent(&c, &env(&e)), after(&e).1), (None, None));
        }
        // Git somewhere else, on PATH: only its bash goes in front, and not even that where a real one is found
        let real = t.join(crate::os::rel(r"else\bin"));
        put(t.join(crate::os::rel(r"else\bin\bash.exe")));
        for d in [r"else\cmd", r"else\mingw64\bin"] {
            put(t.join(d).join("git.exe"));
            assert_eq!(after(&[("PATH", &t.join(d))]), (format!("{};{}", real.display(), t.join(d).display()), None));
        }
        let both = std::env::join_paths([real.clone(), t.join(r"else\cmd")]).unwrap();
        assert_eq!(after(&[("PATH", Path::new(&both))]).0, both.to_string_lossy());
        // no Git, and Windows' bash (Linux) on PATH: our bash in front of it, our git last
        let sys = t.join("System32");
        put(sys.join("bash.exe"));
        let (path, bash) = after(&[("ProgramFiles", &none), ("Path", &sys)]);
        assert_eq!((path, bash), (format!("{};{};{}", ours.parent().unwrap().display(), sys.display(), c.llm_root.join(crate::os::rel(r"runtime\git\cmd")).display()), Some(ours.clone())));
        // a git.exe that brings no bash: git stays theirs, bash is ours
        put(t.join(crate::os::rel(r"mini\cmd\git.exe")));
        assert_eq!(after(&[("PATH", &t.join(crate::os::rel(r"mini\cmd")))]), (format!("{};{}", ours.parent().unwrap().display(), t.join(crate::os::rel(r"mini\cmd")).display()), Some(ours)));
        let _ = std::fs::remove_dir_all(&t);
    }

    /// one turn of the real Pi with the stand-in model (app\test\fake.py, on a free port of 127.0.0.1), which asks for one
    /// command. The PC has no Git (`lame`: a git.exe without a bash); its PATH has a bash.exe that is no bash, as Windows' own
    /// is none for us
    fn command_in_pi(lame: bool, own_shell: Option<&str>) -> (Value, Value) {
        let t = std::env::temp_dir().join(format!("od-git-{}", rand_hex(4)));
        let c = config(&t);
        let win = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let (path, work) = (t.join("path"), t.join("work"));
        for d in [&path, &work] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::copy(win.join(crate::os::rel(r"System32\where.exe")), path.join("where.exe")).unwrap();
        for f in ["bash.exe", "git.exe"].iter().take(1 + lame as usize) {
            std::fs::copy(win.join(crate::os::rel(r"System32\hostname.exe")), path.join(f)).unwrap();
        }
        if let Some(s) = own_shell {
            crate::util::write_json(&c.agent_dir.join("settings.json"), &json!({"shellPath": s})).unwrap();
        }
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        std::fs::copy(c.llm_root.join(crate::os::rel(r"app\test\fake.py")), t.join("fake.py")).unwrap();
        let mut fake = hidden(Command::new(crate::os::python_in(&c.llm_root)).args(["-X", "utf8", "fake.py"]).current_dir(&t).env("FAKE_PORT", port.to_string())).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        for _ in 0..100 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let vars = env(&[("SystemRoot", &win), ("Path", &path), ("ProgramFiles", &t.join("none")), ("TEMP", &t), ("USERPROFILE", &t), ("APPDATA", &t), ("LOCALAPPDATA", &t)]);
        let (end, set) = with_vars(vars, || {
            let (be, _rx) = crate::core::Shared::new(c.clone());
            let card = json!({"id": "f", "label": "F", "kind": "endpoint", "endpoint": {"baseUrl": format!("http://127.0.0.1:{}/v1", port)}, "api": {"modelId": "fake", "contextWindow": 65536, "maxTokens": 4096}});
            let dir = be.agent_dir_for(&card);
            let set = read_json(&dir.join("settings.json")).unwrap_or(Value::Null)["shellPath"].clone();
            let opts = SpawnOpts { agent_dir: Some(dir), ..Default::default() };
            let mut p = be.pi_command(&work.to_string_lossy(), None, None, &opts, Some(&card)).stderr(Stdio::null()).spawn().unwrap();
            let (mut to, from) = (p.stdin.take().unwrap(), BufReader::new(p.stdout.take().unwrap()));
            writeln!(to, "{}", json!({"type": "prompt", "message": "TOOLBASH"})).unwrap();
            let mut end = Value::Null;
            for l in from.lines().map_while(Result::ok) {
                let e: Value = serde_json::from_str(&l).unwrap_or(Value::Null);
                match e["type"].as_str() {
                    Some("extension_ui_request") if e["method"] == "select" => writeln!(to, "{}", json!({"type": "extension_ui_response", "id": e["id"], "value": "Allow"})).unwrap(),
                    Some("tool_execution_end") => {
                        end = e;
                        break;
                    }
                    Some("agent_end") => break,
                    _ => {}
                }
            }
            let _ = p.kill();
            let _ = p.wait();
            (end, set)
        });
        let _ = fake.kill();
        let _ = fake.wait();
        let _ = std::fs::remove_dir_all(&t);
        (end, set)
    }
    #[test]
    fn a_local_model_runs_a_command_on_a_pc_without_git() {
        for lame in [false, true] {
            let (end, _) = command_in_pi(lame, None);
            assert_eq!((&end["isError"], end["result"]["content"][0]["text"].as_str().map(str::trim)), (&json!(false), Some("qd-bash-ok")), "{lame} {end}");
        }
        // a shell the owner chose in Pi's own settings stays theirs
        assert_eq!(command_in_pi(false, Some(r"D:\of the owner\bash.exe")).1, json!(r"D:\of the owner\bash.exe"));
    }
}
