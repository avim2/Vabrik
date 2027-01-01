// Vabrik among the programs of this Linux (install.rs, remove.rs): an entry for the desktop's menu, and the plain questions that are asked while no
// window of Vabrik's own is there. win_apps.rs does the same on Windows. The entry (~/.local/share/applications) also says where Vabrik is.
use crate::install::DESK_EXE;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// the place where entries are kept; None: this account's own (a test has a folder)
pub type Root = Option<&'static str>;
pub const REAL: Root = None;
fn folder(root: Root) -> Option<PathBuf> {
    root.map(PathBuf::from).or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or(super::home().map(|h| h.join(".local/share"))).map(|d| d.join("applications")))
}
/// two Vabriks in two folders are two entries
fn file(root: Root, dir: &Path) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let n: String = Sha256::digest(dir.as_os_str().as_encoded_bytes()).iter().take(4).map(|b| format!("{:02x}", b)).collect();
    Some(folder(root)?.join(format!("vabrik-{}.desktop", n)))
}
/// a word in an entry: in quotes, with what has a meaning there marked, and a % twice
fn word(p: &Path) -> String {
    let t = p.to_string_lossy();
    let mut o = String::from("\"");
    for c in t.chars() {
        match c {
            '"' | '`' | '$' => o.extend(['\\', '\\', c]),
            '\\' => o.push_str("\\\\\\\\"),
            '%' => o.push_str("%%"),
            c => o.push(c),
        }
    }
    o + "\""
}
pub fn list(root: Root, dir: &Path, _bytes: u64) -> Result<(), String> {
    let bad = |e: &dyn std::fmt::Display| format!("Vabrik could not be put into this desktop's menu: {}", e);
    if dir.to_string_lossy().contains(['\n', '\r']) {
        return Err(bad(&"the folder's name has a line break in it"));
    }
    let f = file(root, dir).ok_or_else(|| bad(&"this account has no folder of its own"))?;
    // (the entry's picture is the window's; without it the entry has none, and that is no reason to leave the entry out)
    let icon = crate::ui::look::window_icon(0);
    let _ = crate::media::save_png(&crate::media::Pix { w: icon.width, h: icon.height, rgba: icon.rgba }, &dir.join("desk/vabrik.png"));
    let t = format!(
        "[Desktop Entry]\nType=Application\nName=Vabrik\nComment=Models at work on this PC\nExec={}\nIcon={}\nPath={}\nTerminal=false\nCategories=Development;\nX-Vabrik-Folder={}\nActions=remove;\n\n[Desktop Action remove]\nName=Remove Vabrik\nExec={} --remove\n",
        word(&dir.join(DESK_EXE)),
        dir.join("desk/vabrik.png").display(),
        dir.join("desk").display(),
        dir.display(),
        word(&dir.join(DESK_EXE))
    );
    std::fs::create_dir_all(f.parent().unwrap_or(Path::new("/"))).and_then(|_| std::fs::write(&f, t)).map_err(|e| bad(&e))
}
/// an entry that is there already is written once more
pub fn relist(root: Root, dir: &Path, _version: &str) -> Result<(), String> {
    if file(root, dir).is_some_and(|f| f.is_file()) { list(root, dir, 0) } else { Ok(()) }
}
/// do both ways lead to the same folder? (a home folder may be a link to another drive)
pub fn same_place(a: &Path, b: &Path) -> bool {
    a == b || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}
/// the folders in which Vabrik is, as the entries say
pub fn listed(root: Root) -> Vec<PathBuf> {
    entries(root).into_iter().map(|e| e.1).collect()
}
/// each entry, and the folder it is for
fn entries(root: Root) -> Vec<(PathBuf, PathBuf)> {
    let Some(d) = folder(root) else { return vec![] };
    let ours = |e: &std::fs::DirEntry| { let n = e.file_name().to_string_lossy().into_owned(); n.starts_with("vabrik-") && n.ends_with(".desktop") };
    std::fs::read_dir(d).into_iter().flatten().flatten().filter(ours).filter_map(|e| Some((e.path(), std::fs::read_to_string(e.path()).ok()?.lines().find_map(|l| l.strip_prefix("X-Vabrik-Folder=").map(PathBuf::from))?))).collect()
}
/// the word `vabrik` in terminals: a second name for the program in that folder
pub fn own_word(at: &Path, dir: &Path) -> Result<(), String> {
    crate::onpath::put(at, dir, true)
}
/// what a removed Vabrik takes out of this desktop; what could not be done
pub fn forget(dir: &Path) -> Vec<Result<(), String>> {
    let l = entries(REAL).into_iter().filter(|e| same_place(&e.1, dir)).map(|e| e.0);
    let entry = l.map(|f| std::fs::remove_file(&f).map_err(|e| format!("The menu entry {} could not be deleted: {}", f.display(), e))).fold(Ok(()), |a, b| a.and(b));
    let link = match super::home().map(|h| h.join(".local/bin/vabrik")) {
        Some(l) => crate::onpath::put(&l, dir, false),
        None => Ok(()),
    };
    vec![entry, link, no_service(&dir.join(DESK_EXE))]
}
/// the person's own service manager; it answers only where they are signed in
fn service(words: &[&str]) -> Result<(), String> {
    let o = Command::new("systemctl").arg("--user").args(words).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) }
}
/// Vabrik runs there all the time: after a setup by hand it goes on
pub fn goes_on(exe: &Path) -> Result<(), String> {
    use crate::boxunit::{UNIT, file, runs};
    match file() {
        Some((_, Some(t))) if runs(&t, exe) => service(&["start", UNIT]).map_err(|e| format!("Vabrik's service did not start again: {}. \"vabrik box on\" starts it.", e)),
        _ => Ok(()),
    }
}
/// ... and its service goes with it
fn no_service(exe: &Path) -> Result<(), String> {
    use crate::boxunit::{UNIT, file, runs};
    let Some((f, Some(t))) = file() else { return Ok(()) };
    if !runs(&t, exe) {
        return Ok(());
    }
    let _ = service(&["disable", "--now", UNIT]);
    std::fs::remove_file(&f).map_err(|e| format!("The service {} could not be deleted: {}", f.display(), e))?;
    let _ = service(&["daemon-reload"]);
    Ok(())
}
/// programs that run from in there
pub fn running(dir: &Path) -> Vec<String> {
    let real = std::fs::canonicalize(dir).unwrap_or(dir.into());
    let mut v: Vec<String> = super::programs().into_iter().filter(|(pid, _)| super::place_of(*pid).is_some_and(|p| { let p = Path::new(&p); crate::util::inside(p, dir) || crate::util::inside(p, &real) })).map(|p| p.1).collect();
    v.sort();
    v.dedup();
    v
}
/// that program is gone, or `ms` are over
pub fn wait_gone(id: u32, ms: u32) {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms as u64);
    while super::programs().iter().any(|p| p.0 == id) && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
/// a folder this program runs from goes. (Linux lets go of a running program's file at once)
pub fn goes_later(d: &Path) {
    let _ = std::fs::remove_dir_all(d);
}

// ---------------------------------------------------------------- setting up
/// a folder that a person could give
pub const SOMEWHERE: &str = "/opt/vabrik";
pub fn tar() -> PathBuf {
    "/usr/bin/tar".into()
}
/// ... leaves that out, at the top of the package only
pub fn leave(cmd: &mut Command, what: &str) {
    cmd.args(["--anchored", "--exclude", what]);
}
/// does that program run?
pub fn held(exe: &Path) -> bool {
    let real = std::fs::canonicalize(exe).unwrap_or(exe.into());
    super::programs().iter().any(|p| super::place_of(p.0).is_some_and(|at| Path::new(&at) == real))
}
/// (`list` makes the entry in the menu, and there never was one with an older name)
pub const PLACES: &str = "";
pub fn start_menu(_dir: &Path) -> Result<(), String> {
    Ok(())
}
pub fn follow(_dir: &Path, _places: &str) -> Result<(), String> {
    Ok(())
}

// ---------------------------------------------------------------- questions
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Asks {
    Note,
    Warn,
    /// OK or Cancel
    Go,
    /// Yes, No or Cancel
    YesNo,
    /// Try again or Cancel
    Again,
}
fn there(name: &str) -> bool {
    ["/usr/bin", "/usr/local/bin", "/bin"].iter().any(|d| Path::new(d).join(name).is_file())
}
/// is there nothing to ask the person with, neither a terminal nor a small window? Then it is done in a terminal of its own
pub fn nothing_to_ask_with() -> bool {
    use std::io::IsTerminal;
    !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) && !super::no_screen() && !there("zenity") && !there("kdialog")
}
/// Some(true): OK, Yes, Again; Some(false): No; None: Cancel. In the terminal it was started from, else in a small window of the desktop's
pub fn ask(text: &str, how: Asks) -> Option<bool> {
    use std::io::{BufRead, IsTerminal, Write};
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        let q = match how { Asks::Note | Asks::Warn => "", Asks::Go => "Go on? [y/N] ", Asks::YesNo => "[y]es, [n]o, or Enter to stop: ", Asks::Again => "Try again? [y/N] " };
        print!("{}\n{}", text, q);
        let _ = std::io::stdout().flush();
        if q.is_empty() {
            return Some(true);
        }
        let mut l = String::new();
        let _ = std::io::stdin().lock().read_line(&mut l);
        return match l.trim().to_lowercase().as_str() { "y" | "yes" => Some(true), "n" | "no" if how == Asks::YesNo => Some(false), _ => None };
    }
    let kde = !there("zenity") && there("kdialog");
    let mut c = Command::new(if kde { "kdialog" } else { "zenity" });
    if kde {
        // (its answers: 0 yes, 1 no, 2 cancel)
        c.args(["--title", "Vabrik"]);
        match how {
            Asks::Note => c.arg("--msgbox"),
            Asks::Warn => c.arg("--sorry"),
            Asks::Go => c.arg("--warningcontinuecancel"),
            Asks::YesNo => c.arg("--yesnocancel"),
            Asks::Again => c.args(["--continue-label", "Try again", "--warningcontinuecancel"]),
        };
        c.arg(text);
        return match c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status() {
            Ok(s) if s.success() => Some(true),
            Ok(s) if how == Asks::YesNo && s.code() == Some(1) => Some(false),
            _ => None,
        };
    }
    c.args(["--title=Vabrik", "--no-markup", "--width=420"]).arg(format!("--text={}", text));
    match how {
        Asks::Note => c.arg("--info"),
        Asks::Warn => c.arg("--warning"),
        Asks::Go => c.arg("--question"),
        Asks::YesNo => c.args(["--question", "--extra-button=Stop"]),
        Asks::Again => c.args(["--question", "--ok-label=Try again", "--cancel-label=Stop"]),
    };
    match c.stdin(Stdio::null()).stderr(Stdio::null()).output() {
        Ok(o) if o.status.success() => Some(true),
        Ok(o) if how == Asks::YesNo && o.stdout.is_empty() => Some(false),
        Ok(_) => None,
        Err(_) => {
            eprintln!("{}", text);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_entry_says_where_vabrik_is_and_goes_with_it() {
        let t = std::env::temp_dir().join(format!("od-apps-{}", crate::util::rand_hex(4)));
        let root: Root = Some(Box::leak(t.to_string_lossy().into_owned().into_boxed_str()));
        let (a, b) = (Path::new("/opt/My Vabrik"), Path::new("/home/x/100% \"mine\""));
        assert!(relist(root, a, "1").is_ok() && listed(root).is_empty());
        assert!(list(root, a, 0).is_ok() && list(root, b, 0).is_ok() && list(root, a, 0).is_ok());
        let mut l = listed(root);
        l.sort();
        assert_eq!(l, [b, a].map(PathBuf::from));
        assert_eq!(word(b), "\"/home/x/100%% \\\\\"mine\\\\\"\"");
        let e = std::fs::read_to_string(file(root, a).unwrap()).unwrap();
        assert!(e.contains("[Desktop Action remove]\nName=Remove Vabrik\nExec=\"/opt/My Vabrik/desk/vabrik\" --remove\n"), "{e}");
        assert!(list(root, Path::new("/a\nExec=x"), 0).is_err());
        let _ = std::fs::remove_dir_all(&t);
    }
}
