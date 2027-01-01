// How a project is tested, read from what lies in its folder (tested.rs runs what is found here).
// Only this reader finds a command. No model names one: it can only write tests where its language keeps them, as any person would.
use crate::util::*;
use serde_json::Value;
use std::path::Path;

/// one way to test a part of the project
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// the command, and what else is tried where that one has no program or no tests
    pub cmds: Vec<String>,
    /// the file that says so
    pub from: String,
    /// what has to be there first: the command that gets it, and the file it depends on
    pub setup: Option<(String, String)>,
}
/// what was found: a script that runs everything comes before the parts
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ways {
    pub scripts: Vec<Part>,
    pub parts: Vec<Part>,
}
impl Ways {
    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty() && self.parts.is_empty()
    }
    /// another one means that the project is tested in another way now
    pub fn mark(&self) -> String {
        crate::egress::sha256_hex(format!("{:?}", self).as_bytes())[..16].to_string()
    }
}

/// folders with other people's code, or with what a build makes
const SKIP: [&str; 22] = [
    "node_modules", "target", "vendor", "dist", "build", "out", "bin", "obj", "venv", "env", "__pycache__", "third_party", "third-party", "external", "deps", "examples", "example", "docs", "assets", "coverage", "packages", "tmp",
];
const NAMES: [&str; 9] = ["test", "tests", "run_tests", "run-tests", "runtests", "test-all", "test_all", "test_everything", "run_all_tests"];
const MOST: usize = 5;

fn text(p: &Path) -> String {
    // (a file nobody writes by hand is none of these)
    if std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() < 2_000_000) { std::fs::read_to_string(p).unwrap_or_default().trim_start_matches('\u{feff}').to_string() } else { String::new() }
}
fn names(d: &Path) -> Vec<String> {
    let mut l: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().take(3000).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    l.sort();
    l
}
/// a file that says how a project is built or tested: with another one of these the tests may come out differently
pub fn says_how(path: &str) -> bool {
    let n = path.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    ["cargo.toml", "cargo.lock", "package.json", "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "tsconfig.json", "go.mod", "go.sum", "pom.xml", "pyproject.toml", "requirements.txt", "pytest.ini", "cmakelists.txt", "makefile", "deno.json", "project.godot", "package.blood"].contains(&n.as_str())
        || [".csproj", ".sln", ".slnx", ".gradle", ".kts", ".tscn", ".tres"].iter().any(|e| n.ends_with(e))
}
fn part(cmd: String, from: String) -> Part {
    Part { cmds: vec![cmd], from, setup: None }
}

/// a script of the project's own that runs its tests
fn scripts(d: &Path) -> Vec<Part> {
    let ends: &[&str] = if cfg!(windows) { &["cmd", "bat", "ps1", "sh", "py", "mjs", "js"] } else { &["sh", "py", "mjs", "js"] };
    let mut out = vec![];
    for dir in ["", "scripts", "script", "tools", "ci"] {
        let at = d.join(dir);
        let have = names(&at);
        for n in NAMES {
            for e in ends {
                // (test.py and test.js at the top may be anything)
                if dir.is_empty() && matches!(*e, "py" | "mjs" | "js") && !n.contains("run") && !n.contains("all") {
                    continue;
                }
                let Some(f) = have.iter().find(|f| f.eq_ignore_ascii_case(&format!("{}.{}", n, e))) else { continue };
                if text(&at.join(f)).trim().is_empty() {
                    continue;
                }
                let rel = if dir.is_empty() { f.clone() } else { format!("{}/{}", dir, f) };
                out.push(part(
                    match *e {
                        "cmd" | "bat" => format!(".\\{}", rel.replace('/', "\\")),
                        "ps1" => format!("powershell -NoProfile -ExecutionPolicy Bypass -File {}", rel.replace('/', "\\")),
                        "sh" => format!("bash {}", rel),
                        "py" => format!("{} {}", python(), rel),
                        _ => format!("node {}", rel),
                    },
                    rel,
                ));
            }
        }
    }
    out.truncate(3);
    out
}
fn python() -> &'static str {
    if cfg!(windows) { "python" } else { "python3" }
}

/// `test "it catches" { … }` in one of the project's own files: without any, `bgd test` ends as if something had failed
fn blood_tests(d: &Path) -> bool {
    fn any(d: &Path, deep: usize, left: &mut usize) -> bool {
        let mut below = vec![];
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if *left == 0 || n.starts_with('.') || matches!(n.as_str(), "addons" | "bin") {
                continue;
            }
            *left -= 1;
            match e.file_type() {
                Ok(t) if t.is_dir() => below.push(e.path()),
                Ok(t) if t.is_file() && n.ends_with(".blood") && text(&e.path()).lines().any(|l| l.trim_start().strip_prefix("test").is_some_and(|r| r.trim_start().starts_with(['"', '{']))) => return true,
                _ => {}
            }
        }
        deep > 0 && below.iter().any(|p| any(p, deep - 1, left))
    }
    any(d, 4, &mut 3000)
}

/// the ways of one folder, each with the name of its kind
fn of(d: &Path, sub: &str) -> Vec<(&'static str, Part)> {
    let have = names(d);
    let has = |n: &str| have.iter().any(|x| x == n);
    let q = if sub.contains(' ') { format!("\"{}\"", sub) } else { sub.to_string() };
    let from = |f: &str| if sub.is_empty() { f.to_string() } else { format!("{}/{}", sub, f) };
    // (the same command for a folder below)
    let at = |top: &str, below: String| if sub.is_empty() { top.to_string() } else { below };
    let mut out = vec![];
    if has("Cargo.toml") {
        out.push(("cargo", part(at("cargo test", format!("cargo test --manifest-path {}", if sub.contains(' ') { format!("\"{}/Cargo.toml\"", sub) } else { format!("{}/Cargo.toml", sub) })), from("Cargo.toml"))));
    }
    // (a game with Blood in it: the kit is found by its name, gamekit.rs)
    if has("package.blood") && blood_tests(d) {
        out.push(("blood", part(at("bgd test", format!("bgd test {}", q)), from("package.blood"))));
    }
    if has("package.json") {
        let v: Value = serde_json::from_str(&text(&d.join("package.json"))).unwrap_or_default();
        let script = |n: &str| v["scripts"][n].as_str().is_some_and(|t| !t.trim().is_empty() && !t.contains("no test specified"));
        // (without tests: that it still builds is worth knowing too)
        if let Some(what) = ["test", "build"].into_iter().find(|n| script(n)) {
            let (pm, there, get, lock) = if has("pnpm-lock.yaml") {
                ("pnpm", "--dir", "install --frozen-lockfile", "pnpm-lock.yaml")
            } else if has("yarn.lock") {
                ("yarn", "--cwd", "install --frozen-lockfile", "yarn.lock")
            } else if has("bun.lock") || has("bun.lockb") {
                ("bun", "--cwd", "install --frozen-lockfile", if has("bun.lock") { "bun.lock" } else { "bun.lockb" })
            } else if has("package-lock.json") {
                ("npm", "--prefix", "ci", "package-lock.json")
            } else {
                ("npm", "--prefix", "install --no-package-lock", "package.json")
            };
            let pre = if sub.is_empty() { pm.to_string() } else { format!("{} {} {}", pm, there, q) };
            let mut p = part(format!("{} run {}", pre, what), from("package.json"));
            if ["dependencies", "devDependencies"].iter().any(|k| v[*k].as_object().is_some_and(|o| !o.is_empty())) {
                p.setup = Some((format!("{} {}", pre, get), from(lock)));
            }
            out.push(("node", p));
        }
    }
    if has("go.mod") {
        out.push(("go", part(at("go test ./...", format!("go test -C {} ./...", q)), from("go.mod"))));
    }
    if let Some(f) = have.iter().find(|n| [".sln", ".slnx"].iter().any(|e| n.to_lowercase().ends_with(e))).or_else(|| have.iter().find(|n| n.to_lowercase().ends_with(".csproj"))) {
        out.push(("dotnet", part(at("dotnet test", format!("dotnet test {}", q)), from(f))));
    }
    let wrap = if cfg!(windows) { "gradlew.bat" } else { "gradlew" };
    if has(wrap) {
        let run = if cfg!(windows) { ".\\gradlew.bat" } else { "./gradlew" };
        out.push(("gradle", part(at(&format!("{} test", run), format!("{} -p {} test", if cfg!(windows) { format!(".\\{}\\gradlew.bat", sub) } else { format!("./{}/gradlew", sub) }, q)), from(wrap))));
    } else if has("pom.xml") {
        out.push(("maven", part(at("mvn -q test", format!("mvn -q -f {} test", q)), from("pom.xml"))));
    }
    let py = |n: &String| n.to_lowercase().ends_with(".py") && (n.to_lowercase().starts_with("test_") || n.to_lowercase().ends_with("_test.py"));
    let below = |n: &str| names(&d.join(n)).iter().any(py);
    if has("pytest.ini") || has("conftest.py") || have.iter().any(py) || below("tests") || below("test") || text(&d.join("pyproject.toml")).contains("[tool.pytest") {
        let f = ["pytest.ini", "conftest.py", "pyproject.toml"].into_iter().find(|n| has(n)).unwrap_or(if below("tests") { "tests" } else if below("test") { "test" } else { "test_*.py" });
        let mut p = part(at(&format!("{} -m pytest -q", python()), format!("{} -m pytest -q {}", python(), q)), from(f));
        p.cmds.push(at(&format!("{} -m unittest discover", python()), format!("{} -m unittest discover -s {}", python(), q)));
        out.push(("python", p));
    }
    if has("CMakeLists.txt") {
        let t = text(&d.join("CMakeLists.txt")).to_lowercase();
        if t.contains("enable_testing") || t.contains("include(ctest") {
            let (s, b) = (at(".", q.clone()), at("build", format!("{}/build", sub)));
            let b = if b.contains(' ') { format!("\"{}\"", b) } else { b };
            out.push(("cmake", part(format!("cmake -S {} -B {} && cmake --build {} && ctest --test-dir {} --output-on-failure", s, b, b, b), from("CMakeLists.txt"))));
        }
    }
    if has("deno.json") || has("deno.jsonc") {
        out.push(("deno", part(at("deno test -A", format!("deno test -A {}", q)), from("deno.json"))));
    }
    if has("pubspec.yaml") && have.iter().any(|n| n == "test") {
        let flutter = text(&d.join("pubspec.yaml")).contains("sdk: flutter");
        if sub.is_empty() {
            out.push(("dart", part(if flutter { "flutter test" } else { "dart test" }.into(), from("pubspec.yaml"))));
        }
    }
    if has("Package.swift") {
        out.push(("swift", part(at("swift test", format!("swift test --package-path {}", q)), from("Package.swift"))));
    }
    if has("mix.exs") && sub.is_empty() {
        out.push(("mix", part("mix test".into(), from("mix.exs"))));
    }
    if out.is_empty() && let Some(name) = ["Makefile", "makefile"].into_iter().find(|n| have.iter().any(|h| h == n)) && text(&d.join(name)).lines().any(|l| l.starts_with("test:")) {
        out.push(("make", part(at("make test", format!("make -C {} test", q)), from(name))));
    }
    out
}

/// how this project is tested, as far as its files say it
pub fn find(d: &Path) -> Ways {
    let mut parts = of(d, "");
    let kinds: Vec<&str> = parts.iter().map(|p| p.0).collect();
    // (a folder below counts where it is of another kind than the top: a website beside a server)
    for n in names(d) {
        let plain = !n.starts_with('.') && n.chars().all(|c| c.is_alphanumeric() || " _-.".contains(c));
        if !plain || SKIP.contains(&n.to_lowercase().as_str()) || !std::fs::symlink_metadata(d.join(&n)).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        parts.extend(of(&d.join(&n), &n).into_iter().filter(|p| !kinds.contains(&p.0) && !(p.0 == "python" && matches!(n.as_str(), "tests" | "test"))));
    }
    parts.truncate(MOST);
    Ways { scripts: scripts(d), parts: parts.into_iter().map(|p| p.1).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(files: &[(&str, &str)]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("vabrik-finds-{}", rand_hex(4)));
        std::fs::create_dir_all(&d).unwrap();
        for (n, t) in files {
            let p = d.join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
        d
    }
    fn cmds(files: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
        let d = room(files);
        let w = find(&d);
        let _ = std::fs::remove_dir_all(&d);
        (w.scripts.iter().map(|p| p.cmds[0].clone()).collect(), w.parts.iter().map(|p| p.cmds[0].clone()).collect())
    }
    #[test]
    fn each_language_says_how_it_is_tested() {
        let one = |files: &[(&str, &str)], want: &[&str]| assert_eq!(cmds(files).1, want.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{:?}", files);
        one(&[("a.txt", "x")], &[]);
        one(&[("Cargo.toml", "[package]")], &["cargo test"]);
        let t = "fn a() -> u32 { 1 }\n\ntest \"one\" { assert a() == 1 }\n";
        one(&[("package.blood", "x"), ("project.godot", "x"), ("addons/blood/package.blood", "x"), ("game/swarm.blood", t)], &["bgd test"]);
        one(&[("my game/package.blood", "x"), ("my game/project.godot", "x"), ("my game/swarm.blood", t)], &["bgd test \"my game\""]);
        // (none of its own: those of the add-on are not the game's, and `tested` is no test)
        one(&[("package.blood", "x"), ("project.godot", "x"), ("addons/blood/a.blood", t), ("swarm.blood", "let tested = 1\n// test \"x\" {\n")], &[]);
        one(&[("package.json", r#"{"scripts":{"test":"vitest run"}}"#)], &["npm run test"]);
        one(&[("package.json", r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1","build":"vite build"}}"#), ("pnpm-lock.yaml", "x")], &["pnpm run build"]);
        one(&[("package.json", r#"{"scripts":{"start":"x"}}"#)], &[]);
        one(&[("go.mod", "module a")], &["go test ./..."]);
        one(&[("package.json", "\u{feff}{\"scripts\":{\"test\":\"vitest run\"}}")], &["npm run test"]);
        one(&[("App.slnx", "<Solution/>")], &["dotnet test"]);
        one(&[("makefile", "all:\n\ntest:\n\techo\n")], &["make test"]);
        one(&[("tests/test_a.py", "x")], &[&format!("{} -m pytest -q", python())]);
        one(&[("pom.xml", "x")], &["mvn -q test"]);
        one(&[("CMakeLists.txt", "project(a)\nenable_testing()")], &["cmake -S . -B build && cmake --build build && ctest --test-dir build --output-on-failure"]);
        one(&[("CMakeLists.txt", "project(a)")], &[]);
        one(&[("Makefile", "all:\n\techo\ntest:\n\techo")], &["make test"]);
        // a server with a website below it, but not what others wrote, nor the same kind again
        one(&[("Cargo.toml", "[workspace]"), ("web/package.json", r#"{"scripts":{"test":"x"}}"#), ("core/Cargo.toml", "x"), ("node_modules/a/package.json", r#"{"scripts":{"test":"x"}}"#)], &["cargo test", "npm --prefix web run test"]);
        one(&[("my api/go.mod", "x")], &["go test -C \"my api\" ./..."]);
        // (a name that a shell would read as more than a name is left alone)
        one(&[("a&b/go.mod", "x")], &[]);
    }
    #[test]
    fn a_script_of_its_own_comes_first() {
        let (s, p) = cmds(&[("scripts/test.sh", "echo"), ("Cargo.toml", "x")]);
        assert_eq!((s, p.len()), (vec!["bash scripts/test.sh".to_string()], 1));
        assert!(cmds(&[("test.py", "x"), ("test.js", "x"), ("scripts/test.sh", " \n")]).0.is_empty());
        assert_eq!(cmds(&[("run_tests.py", "x")]).0, vec![format!("{} run_tests.py", python())]);
    }
    #[test]
    fn what_a_website_needs_first_is_known() {
        let d = room(&[("package.json", r#"{"scripts":{"test":"x"},"devDependencies":{"a":"1"}}"#), ("package-lock.json", "{}")]);
        let w = find(&d);
        assert_eq!(w.parts[0].setup, Some(("npm ci".into(), "package-lock.json".into())));
        let was = w.mark();
        std::fs::write(d.join("Cargo.toml"), "x").unwrap();
        assert_ne!(find(&d).mark(), was);
        let _ = std::fs::remove_dir_all(&d);
    }
}
