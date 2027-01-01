// "Use vabrik in terminals" on Linux: a link to the small program for a terminal in ~/.local/bin, where shells look for an account's own programs.
// Only the owner's press puts it there; removing Vabrik takes it out. A file of that name that is not this Vabrik's link is never touched.
use crate::util::Config;
use std::path::{Path, PathBuf};

fn program(root: &Path) -> PathBuf {
    root.join("bin").join("vabrik")
}
fn link() -> Option<PathBuf> {
    Some(crate::os::home()?.join(".local/bin/vabrik"))
}
fn is_ours(l: &Path, root: &Path) -> bool {
    std::fs::read_link(l).is_ok_and(|t| t == program(root) || t.ends_with("bin/vabrik") && t.ancestors().nth(2).is_some_and(|r| crate::os::same_place(r, root)))
}
/// is there a program for a terminal beside this Vabrik?
pub fn can(cfg: &Config) -> bool {
    program(&cfg.llm_root).is_file() || cfg.test_mode
}
/// (a test has a file for it and never touches this account's own folder)
pub fn on(cfg: &Config) -> bool {
    if cfg.test_mode {
        return cfg.state_dir.join("onpath-test").exists();
    }
    link().is_some_and(|l| is_ours(&l, &cfg.llm_root))
}
pub fn set(cfg: &Config, on: bool) -> Result<(), String> {
    if cfg.test_mode {
        let f = cfg.state_dir.join("onpath-test");
        return if on { std::fs::write(f, "") } else { std::fs::remove_file(f) }.map_err(|e| e.to_string());
    }
    put(&link().ok_or("This account has no folder of its own.")?, &cfg.llm_root, on)
}
pub fn put(l: &Path, root: &Path, on: bool) -> Result<(), String> {
    let bad = |e: std::io::Error| format!("{} could not be changed: {}", l.display(), e);
    if is_ours(l, root) {
        return if on { Ok(()) } else { std::fs::remove_file(l).map_err(bad) };
    }
    if !on {
        return Ok(());
    }
    if std::fs::symlink_metadata(l).is_ok() {
        return Err(format!("{} is there already and belongs to something else. Vabrik leaves it as it is.", l.display()));
    }
    std::fs::create_dir_all(l.parent().unwrap_or(Path::new("/"))).map_err(bad)?;
    std::os::unix::fs::symlink(program(root), l).map_err(bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_file_that_is_not_ours_is_never_touched() {
        let t = std::env::temp_dir().join(format!("od-onpath-{}", crate::util::rand_hex(4)));
        let (l, root) = (t.join("bin/vabrik"), t.join("Vabrik"));
        assert!(put(&l, &root, true).is_ok() && is_ours(&l, &root) && put(&l, &root, true).is_ok());
        assert!(put(&l, &t.join("another"), false).is_ok() && is_ours(&l, &root));
        assert!(put(&l, &t.join("another"), true).is_err() && is_ours(&l, &root));
        assert!(put(&l, &root, false).is_ok() && std::fs::symlink_metadata(&l).is_err());
        // the folder by another way to it
        std::fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(&t, t.join("way")).unwrap();
        assert!(put(&l, &t.join("way/Vabrik"), true).is_ok() && is_ours(&l, &root) && !is_ours(&l, &t.join("another")));
        assert!(put(&l, &root, false).is_ok() && std::fs::symlink_metadata(&l).is_err());
        std::fs::write(&l, "mine").unwrap();
        assert!(put(&l, &root, true).is_err() && put(&l, &root, false).is_ok() && std::fs::read(&l).unwrap() == b"mine");
        let _ = std::fs::remove_dir_all(&t);
    }
}
