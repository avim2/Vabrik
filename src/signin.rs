// Signing in to a maker's program. Vabrik never signs in: the owner presses "Sign in" in the window, and the maker's own
// sign-in program opens in a window of its own, the same file the owner could start by hand. Nothing is typed into it, nothing
// is read from it. Where the program is missing, the same button gets it first: Claude Code and Codex through the updater
// (updates.rs), Google's from Google. Then the app only asks that program whether it is
// signed in (claude.rs, codex.rs, gemini.rs, devin.rs).
use crate::util::Config;
use std::path::{Path, PathBuf};

/// the maker a refusal is about, so that a "Sign in" can stand beside it
pub fn of(text: &str) -> Option<&'static str> {
    [("claude", crate::claude::NOT_HERE), ("codex", crate::codex::NOT_HERE), ("gemini", crate::gemini::NOT_HERE), ("devin", crate::devin::NOT_HERE), ("claude", crate::claude::NOT_SIGNED_IN), ("codex", crate::codex::NOT_SIGNED_IN), ("codex", crate::codex::NO_PLAN), ("gemini", crate::gemini::NOT_SIGNED_IN), ("devin", crate::devin::NOT_SIGNED_IN)].into_iter().find(|(_, t)| text.contains(t)).map(|x| x.0)
}

/// is the maker's program on this PC? Looked up every time: it may have come a moment ago
pub fn here(cfg: &Config, prov: &str) -> bool {
    match crate::accounts::of_key(prov).map_or(prov, |_| "claude") {
        "claude" => cfg.claude_now().is_file(),
        "codex" => cfg.codex_bin.is_file(),
        "devin" => cfg.devin_now().is_file(),
        crate::service::PROVIDER => true,
        _ => cfg.gemini_now().is_file(),
    }
}
/// where a program that is missing comes from, in one line. (Claude's package takes about this much room, measured 25 Dec 2026)
pub fn source(prov: &str) -> &'static str {
    match prov {
        "claude" => "From npm, Anthropic's own package, about 300 MB.",
        "codex" => "From npm, OpenAI's own package.",
        "devin" => "From Cognition itself. Its page says how; come back here afterwards.",
        _ => "From Google itself: its Antigravity CLI.",
    }
}
/// Google's own page with its program (looked at on 25 Dec 2026)
pub const GOOGLE_PAGE: &str = "https://antigravity.google/download/";
/// the same program through Windows' own installer. No terms are accepted here: winget asks, and the owner answers in its window
pub const GOOGLE_WINGET: &str = "install --id Google.AntigravityCLI -e --source winget";
#[derive(Debug, PartialEq)]
pub enum Get {
    /// a program and its words, in a window of its own that stays open when something went wrong
    Run(PathBuf, String),
    Page(&'static str),
}
fn google(windows: &Path, winget: Option<&Path>) -> Get {
    match winget {
        Some(w) => Get::Run(windows.join("System32").join("cmd.exe"), format!("/s /c \"\"{}\" {} || pause\"", w.display(), GOOGLE_WINGET)),
        None => Get::Page(GOOGLE_PAGE),
    }
}
/// Windows' installer. (It is an alias of the Store: there, but not a file that can be read)
fn winget() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft").join("WindowsApps").join("winget.exe");
    p.symlink_metadata().is_ok().then_some(p)
}
/// "Get it from Google": only the window's own button calls this, like open(). A page comes back as an address for the browser
pub fn get_google(cfg: &Config) -> Result<Get, String> {
    let win = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()));
    // (a test learns what would be opened, and winget is never run)
    let w = if cfg!(unix) {
        None
    } else if cfg.test_mode { Some(PathBuf::from("winget.exe")) } else { winget() };
    let g = google(&win, w.as_deref());
    if let (Get::Run(f, a), false) = (&g, cfg.test_mode) {
        crate::projects::shell_run(&f.to_string_lossy(), a)?;
    }
    Ok(g)
}

/// what "Sign in" opens: the file, and the word or two its program needs. There is nothing else it can open
fn program(llm_root: &Path, gemini: &Path, devin: &Path, prov: &str) -> Result<(PathBuf, &'static str), String> {
    match prov {
        "claude" => Ok((llm_root.join(if cfg!(unix) { "claude-signin.sh" } else { "claude-signin.cmd" }), "")),
        "codex" => Ok((llm_root.join(if cfg!(unix) { "codex-signin.sh" } else { "codex-signin.cmd" }), "")),
        "gemini" => Ok((gemini.to_path_buf(), "login")),
        "devin" => Ok((devin.to_path_buf(), "auth login")),
        _ => Err("There is nothing to sign in to here.".into()),
    }
}

/// what a person starts by hand in a terminal of their own, on a PC without a screen (boxpc.rs): the same file. It is only named here
pub fn by_hand(cfg: &Config, prov: &str) -> Result<(PathBuf, &'static str), String> {
    program(&cfg.llm_root, &cfg.gemini_now(), &cfg.devin_now(), prov)
}
/// open it. Only the window's own button calls this (the test below holds that); tests learn only what would be opened
pub fn open(cfg: &Config, prov: &str) -> Result<String, String> {
    // (one more account of Claude's: the same file, told in which folder: accounts.rs)
    let more = crate::accounts::of_key(prov).filter(|a| !a.is_empty());
    if prov == "claude" && !crate::accounts::read(cfg).has("") {
        return Err("The first Claude account was removed. Sign in to one that is on the list, under Settings, Accounts.".into());
    }
    let (file, word) = program(&cfg.llm_root, &cfg.gemini_now(), &cfg.devin_now(), more.map_or(prov, |_| "claude"))?;
    if !cfg.test_mode && !file.is_file() {
        return Err(format!("The sign-in program is not where it belongs: {}", file.display()));
    }
    let word = match more {
        Some(a) => crate::accounts::sign_in_word(cfg, &file, a)?,
        None => word.to_string(),
    };
    if !cfg.test_mode {
        crate::projects::shell_run(&file.to_string_lossy(), &word)?;
    }
    Ok(format!("{} {}", file.display(), word).trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_makers_sign_in_programs() {
        let (root, agy) = (Path::new("C:/x"), Path::new("C:/y/agy.exe"));
        let dev = Path::new("C:/y/devin.exe");
        let p = |s| program(root, agy, dev, s);
        assert_eq!(p("claude"), Ok((root.join(crate::os::says("claude-signin.cmd", "claude-signin.sh")), "")));
        assert_eq!(p("codex"), Ok((root.join(crate::os::says("codex-signin.cmd", "codex-signin.sh")), "")));
        assert_eq!(p("gemini"), Ok((agy.to_path_buf(), "login")));
        assert_eq!(p("devin"), Ok((dev.to_path_buf(), "auth login")));
        for s in ["", "local", "node", "claude2", "../claude", "claude & calc"] {
            assert!(p(s).is_err(), "{}", s);
        }
        for (p, t) in [("claude", crate::claude::NOT_HERE), ("codex", crate::codex::NOT_HERE), ("gemini", crate::gemini::NOT_HERE), ("devin", crate::devin::NOT_HERE)] {
            assert_eq!(of(t), Some(p));
        }
        assert_eq!((of("Claude is not signed in on this PC (401)"), of("Codex is not signed in on this PC"), of("Claude: signed in")), (Some("claude"), Some("codex"), None));
    }

    /// Google's program comes from Google: winget with exactly these words, else Google's page. Nobody accepts terms for the owner
    #[test]
    fn google_gives_its_program_itself() {
        let (win, w) = (Path::new("C:/Windows"), Path::new("C:/a b/winget.exe"));
        let Get::Run(f, a) = google(win, Some(w)) else { panic!("not a program") };
        assert_eq!(f, win.join("System32").join("cmd.exe"));
        assert_eq!(a, "/s /c \"\"C:/a b/winget.exe\" install --id Google.AntigravityCLI -e --source winget || pause\"");
        assert!(!a.contains("accept"));
        assert_eq!(google(win, None), Get::Page("https://antigravity.google/download/"));
    }

    /// the file that a new PC gets: the browser sign-in at once, nothing to type, and the program itself (npm makes no claude.cmd there)
    #[test]
    fn the_sign_in_file_of_a_new_pc() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let t = std::fs::read_to_string(root.join("installer").join("claude-signin.cmd")).unwrap();
        assert!(t.contains("\"%CLAUDE_EXE%\" auth login") && !t.contains("/login") && !t.contains("claude.cmd") && !t.contains("%*"), "{}", t);
        assert!(t.contains("CLAUDE_CONFIG_DIR=%~dp0state\\claude") && t.contains("DISABLE_AUTOUPDATER=1"));
        assert!(t.lines().count() > 10 && t.matches('\n').count() == t.matches("\r\n").count(), "Windows line ends");
        let make = std::fs::read_to_string(root.join("installer").join("make.py")).unwrap();
        assert!(make.contains("(\"desk:installer/claude-signin.cmd\", \"claude-signin.cmd\", ())"));
    }

    /// no model, no phone and no other PC opens a sign-in: only the window's own code calls open()
    #[test]
    fn only_the_window_opens_it() {
        fn walk(d: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
            }
        }
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![];
        walk(&src, &mut files);
        let calls = [concat!("signin::", "open("), concat!("signin::", "get_google(")];
        let who: Vec<String> = files.iter().filter(|p| std::fs::read_to_string(p).is_ok_and(|t| calls.iter().any(|c| t.contains(c)))).map(|p| p.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/")).collect();
        assert_eq!(who, ["ui/mod.rs"]);
    }
}
