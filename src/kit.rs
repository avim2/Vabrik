// What this PC can build with. A model that may run commands is told it, in its standing prompt: without that one said "I can't
// build here" of an Android app, on a PC with Android Studio (the owner, 26 Dec 2026). It is found by looking whether files are
// there; no program is started for it, and no folder is searched through.
use std::path::{Path, PathBuf};

type Env = [(String, String)];

fn var<'a>(env: &'a Env, k: &str) -> Option<&'a str> {
    env.iter().find(|(x, _)| x.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
}
/// a path without the name of the owner's account in it, as both bash and cmd have it in their environment
fn shown(env: &Env, p: &Path) -> String {
    let p = p.to_string_lossy();
    if let Some(rest) = var(env, "HOME").filter(|_| cfg!(unix)).and_then(|h| p.strip_prefix(h)) {
        return format!("$HOME{}", rest);
    }
    for k in ["LOCALAPPDATA", "USERPROFILE"] {
        if let Some(rest) = var(env, k).and_then(|v| p.get(..v.len()).filter(|s| s.eq_ignore_ascii_case(v)).map(|_| &p[v.len()..])) {
            return format!("%{}%{}", k, rest);
        }
    }
    p.into_owned()
}
fn on_path(env: &Env, name: &str) -> bool {
    let dirs = var(env, "PATH").map(|p| std::env::split_paths(p).collect::<Vec<_>>()).unwrap_or_default();
    // (Windows has a python.exe there that only opens its shop)
    dirs.iter().filter(|d| !d.ends_with(r"Microsoft\WindowsApps")).any(|d| if cfg!(unix) { d.join(name).is_file() } else { ["exe", "cmd", "bat"].iter().any(|e| d.join(format!("{}.{}", name, e)).is_file()) })
}
fn names_in(d: &Path) -> Vec<String> {
    let mut l: Vec<String> = std::fs::read_dir(d).map(|r| r.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    l.sort();
    l
}

/// what is here, one after the other
fn found(env: &Env) -> Vec<String> {
    let mut l = vec![];
    let at = |k: &str, rest: &str| var(env, k).map(|p| if rest.is_empty() { PathBuf::from(p) } else { Path::new(p).join(rest) });
    let studio = [at("ProgramFiles", r"Android\Android Studio"), at("LOCALAPPDATA", r"Programs\Android Studio"), at("HOME", "android-studio").filter(|_| cfg!(unix)), Some(PathBuf::from("/opt/android-studio")).filter(|_| cfg!(unix))].into_iter().flatten().find(|d| d.is_dir());
    let java = |d: &PathBuf| d.join("bin").join(format!("javac{}", crate::os::EXE)).is_file();
    if let Some(d) = at("JAVA_HOME", "").filter(java) {
        l.push(format!("Java (JAVA_HOME, {})", shown(env, &d)));
    } else if on_path(env, "javac") {
        l.push("Java".into());
    } else if let Some(d) = studio.as_ref().map(|d| d.join("jbr")).filter(java) {
        l.push(format!("Java in {} (comes with Android Studio: set JAVA_HOME to it for a command that needs it)", shown(env, &d)));
    }
    if let Some(d) = [at("ANDROID_HOME", ""), at("ANDROID_SDK_ROOT", ""), at("LOCALAPPDATA", r"Android\Sdk"), at("HOME", "Android/Sdk")].into_iter().flatten().find(|d| d.join("platforms").is_dir() || d.join("platform-tools").is_dir()) {
        let has = |k: &str| Some(names_in(&d.join(k))).filter(|n| !n.is_empty()).map(|n| n.join(", ")).unwrap_or("none".into());
        l.push(format!("the Android SDK in {} (platforms: {}; build-tools: {})", shown(env, &d), has("platforms"), has("build-tools")));
    }
    if at("ProgramFiles(x86)", r"Microsoft Visual Studio\Installer\vswhere.exe").is_some_and(|f| f.is_file()) {
        l.push("Visual Studio or its build tools (vswhere.exe in its Installer folder says where)".into());
    }
    let more: Vec<&str> = [
        ("gradle", "Gradle"), ("mvn", "Maven"), ("flutter", "Flutter"), ("node", "Node.js"), ("python", "Python"), ("py", "Python (as py)"), ("python3", "Python (as python3)"), ("cargo", "Rust"), ("go", "Go"), ("dotnet", ".NET"), ("cmake", "CMake"),
        ("gcc", "GCC"), ("clang", "Clang"), ("php", "PHP"), ("ruby", "Ruby"), ("docker", "Docker"), ("git", "Git"),
    ]
    .iter()
    .filter(|(n, _)| on_path(env, n) && !(["py", "python3"].contains(n) && on_path(env, "python")))
    .map(|x| x.1)
    .collect();
    if !more.is_empty() {
        l.push(format!("on PATH: {}", more.join(", ")));
    }
    l
}

/// for the standing prompt of a model that may run commands here
pub fn told() -> String {
    said(&found(&crate::util::vars()))
}
fn said(l: &[String]) -> String {
    format!(
        "You can run commands on this PC; the owner is asked about each one first. So build what you wrote and try it before you report, and never say that something cannot be built or run here before you looked and tried. {}If something is missing, say what it is, where it comes from and how big it is, and ask the owner before a command downloads or installs it.",
        if l.is_empty() { "Which programs for building are here is not known: look for them. ".to_string() } else { format!("Found here for building: {}. There may be more: look for it. ", l.join("; ")) }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_model_is_told_what_is_here_on_linux() {
        let d = std::env::temp_dir().join(format!("od-kit-{}", crate::util::rand_hex(5)));
        let put = |p: &str| {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::fs::write(d.join(p), "x").unwrap();
        };
        let at = |p: &str| d.join(p).to_string_lossy().into_owned();
        put("anna/Android/Sdk/platforms/android-34/android.jar");
        put("bin/python3");
        put("bin/gcc");
        let env: Vec<(String, String)> = vec![("HOME".into(), at("anna")), ("PATH".into(), format!("{}:{}", at("bin"), at("anna/bin")))];
        let l = found(&env);
        assert_eq!(l, ["the Android SDK in $HOME/Android/Sdk (platforms: android-34; build-tools: none)", "on PATH: Python (as python3), GCC"]);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[cfg(windows)]
    #[test]
    fn a_model_is_told_what_is_here_and_without_the_accounts_name() {
        let d = std::env::temp_dir().join(format!("od-kit-{}", crate::util::rand_hex(5)));
        let put = |p: &str| {
            let f = d.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "x").unwrap();
        };
        let at = |p: &str| d.join(p).to_string_lossy().into_owned();
        let env = |more: &[(&str, String)]| -> Vec<(String, String)> {
            [("ProgramFiles", at("pf")), ("LOCALAPPDATA", at(r"Users\anna\local")), ("USERPROFILE", at(r"Users\anna"))].iter().chain(more).map(|(k, v)| (k.to_string(), v.clone())).collect()
        };
        assert!(found(&env(&[])).is_empty() && said(&[]).contains("look for them"));
        // the PC of 26 Dec: Android Studio with its Java, an SDK, no Java and no Gradle on PATH
        put(r"pf\Android\Android Studio\jbr\bin\javac.exe");
        put(r"Users\anna\local\Android\Sdk\platforms\android-34\android.jar");
        put(r"bin\node.exe");
        put(r"Users\anna\local\Microsoft\WindowsApps\python.exe");
        let path = format!("{};{}", at("bin"), at(r"Users\anna\local\Microsoft\WindowsApps"));
        let l = found(&env(&[("PATH", path.clone())]));
        let t = said(&l);
        assert!(l.len() == 3 && l[0].contains(r"Android Studio\jbr") && l[1].contains(r"%LOCALAPPDATA%\Android\Sdk (platforms: android-34; build-tools: none)"), "{}", t);
        assert!(l[2] == "on PATH: Node.js" && !t.contains("anna") && t.contains("asked about each one"), "{}", t);
        // the owner's own settings come first
        put(r"sdk\platform-tools\adb.exe");
        put(r"sdk\build-tools\35.0.0\aapt2.exe");
        put(r"jdk\bin\javac.exe");
        put(r"bin\python.exe");
        put(r"bin\py.exe");
        let l = found(&env(&[("PATH", path), ("ANDROID_HOME", at("sdk")), ("JAVA_HOME", at("jdk"))]));
        assert!(l[0].starts_with("Java (JAVA_HOME") && l[1].contains("platforms: none; build-tools: 35.0.0") && l[2] == "on PATH: Node.js, Python", "{:?}", l);
        let _ = std::fs::remove_dir_all(&d);
    }
}
