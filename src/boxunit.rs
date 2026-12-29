// The one file that makes Vabrik a service on a Linux PC without a screen (boxpc.rs). The program for a terminal writes it, Vabrik and its
// setup file only find it again: whoever moves Vabrik on or takes it away has to know that it runs there.
use std::path::{Path, PathBuf};

pub const UNIT: &str = "vabrik.service";
/// with this number it asks to be started anew: a new version of itself goes in (renew.rs)
pub const AGAIN: i32 = 75;
const MARK: &str = "# written by \"vabrik box on\"; \"vabrik box off\" takes it away";

/// a word of the service's file: whatever stands in a folder's name, it stays one word
fn word(t: &str) -> String {
    let mut o = String::from("\"");
    for c in t.chars() {
        match c {
            '"' | '\\' => o.extend(['\\', c]),
            '%' => o.push_str("%%"),
            '$' => o.push_str("$$"),
            c => o.push(c),
        }
    }
    o + "\""
}
fn begins(app: &Path) -> Option<String> {
    let a = app.to_str().filter(|a| !a.contains(char::is_control))?;
    Some(format!("ExecStart={} --serve --stay", word(a)))
}
pub fn text(app: &Path) -> Result<String, String> {
    let e = begins(app).ok_or("The name of Vabrik's folder has a sign in it that a service cannot have.")?;
    Ok(format!(
        "{MARK}\n[Unit]\nDescription=Vabrik without a window\n\n[Service]\n{e}\nRestart=on-failure\nRestartForceExitStatus={AGAIN}\nSuccessExitStatus={AGAIN}\nRestartSec=5\nKillMode=mixed\nTimeoutStopSec=30\n\n[Install]\nWantedBy=default.target\n"
    ))
}
/// where it lies, and what is in it now
pub fn file() -> Option<(PathBuf, Option<String>)> {
    let set = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let f = set("XDG_CONFIG_HOME").filter(|p| p.is_absolute()).or_else(|| Some(set("HOME")?.join(".config")))?.join("systemd/user").join(UNIT);
    let t = std::fs::read_to_string(&f).ok();
    Some((f, t))
}
pub fn ours(t: &str) -> bool {
    t.starts_with(MARK)
}
/// the service of this very program?
pub fn runs(t: &str, app: &Path) -> bool {
    ours(t) && begins(app).is_some_and(|e| t.lines().any(|l| l == e))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_folder_stays_one_word_in_the_service() {
        assert_eq!(word("/home/a/Vabrik/desk/vabrik"), "\"/home/a/Vabrik/desk/vabrik\"");
        assert_eq!(word("/a b/50%/$x/\"q\"\\"), "\"/a b/50%%/$$x/\\\"q\\\"\\\\\"");
        let (app, other) = (Path::new("/home/a b/desk/vabrik"), Path::new("/home/a b/2/desk/vabrik"));
        let t = text(app).unwrap();
        assert!(t.contains("\nExecStart=\"/home/a b/desk/vabrik\" --serve --stay\n") && t.contains("WantedBy=default.target"), "{t}");
        assert!(runs(&t, app) && !runs(&t, other) && !runs(&t.replacen("# written", "# mine", 1), app));
        // a line of its own would be another command
        assert!(text(Path::new("/home/a\nExecStartPre=/bin/x/vabrik")).is_err());
    }
}
