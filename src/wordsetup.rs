// The setup file on a PC without a screen (Linux): the same setup as in its window (ui/installui.rs), with its questions in the terminal.
use crate::install::{self, Payload, Progress, gb};
use crate::os;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// what was typed, as a folder: nothing is the one that stands there, and ~ is the person's own
fn typed(t: &str, there: &str, home: Option<&Path>) -> PathBuf {
    let t = t.trim();
    match (t, t.strip_prefix("~/"), home) {
        ("", ..) => there.into(),
        ("~", _, Some(h)) => h.into(),
        (_, Some(rest), Some(h)) => h.join(rest),
        _ => t.into(),
    }
}
/// Enter is a yes. None: the terminal is gone
fn line(q: &str) -> Option<String> {
    print!("{} ", q);
    let _ = std::io::stdout().flush();
    let mut l = String::new();
    (std::io::stdin().lock().read_line(&mut l).ok()? > 0).then(|| l.trim().to_string())
}
fn yes(q: &str) -> bool {
    line(&format!("{} [Y/n]", q)).is_some_and(|a| a.is_empty() || a.to_lowercase().starts_with('y'))
}

pub fn run(p: Result<Payload, String>, dir: Option<String>, listed: bool) -> i32 {
    match walk(p, dir, listed) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}
fn walk(p: Result<Payload, String>, dir: Option<String>, listed: bool) -> Result<(), String> {
    let p = p?;
    if !std::io::stdin().is_terminal() {
        return Err("This PC has no screen, and nobody can be asked here. Without questions it goes like this:  --quiet --dir /home/you/Vabrik".into());
    }
    let there = dir.unwrap_or_else(install::suggest);
    println!("Vabrik {}. It needs {} on the drive.", crate::renew::VERSION, gb(p.unpacked));
    let dir = loop {
        let Some(t) = line(&format!("Which folder? Enter takes {}:", there)) else { return Err("Nothing was changed.".into()) };
        let d = typed(&t, &there, os::home().as_deref());
        match install::may(&p, &d) {
            Ok(_) => match install::older_than(&d) {
                Some(v) if !line(&format!("Vabrik {} is there, and this file holds the older {}. Go back to the older one? [y/N]", v, crate::renew::VERSION)).is_some_and(|a| a.to_lowercase().starts_with('y')) => return Err("Nothing was changed.".into()),
                _ => break d,
            },
            Err(e) => println!("{}", e),
        }
    };
    let mut wants = vec![];
    if !dir.join(install::INSTALLED).is_file() {
        let (id, name, say) = install::PARTS[0];
        println!("{} It can come later, too.", say);
        if line(&format!("{}? y or n, Enter takes n:", name)).is_some_and(|t| matches!(t.trim().to_lowercase().as_str(), "y" | "yes")) {
            wants.push(id.to_string());
        }
    }
    let pr = Arc::new(Mutex::new(Progress::default()));
    install::start(p, dir.clone(), listed, wants, pr.clone(), || ());
    let mut was = String::new();
    let note = loop {
        let (what, part, done) = {
            let p = pr.lock().unwrap();
            (p.what, p.part, p.done.clone())
        };
        if let Some(r) = done {
            println!();
            break r?;
        }
        let now = format!("{} {:.0}%", what, part * 100.0);
        if now != was {
            print!("\r\x1b[K{}", now);
            let _ = std::io::stdout().flush();
            was = now;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    println!("Vabrik is in {}.", dir.display());
    if let Some(n) = note {
        println!("{}", n);
    }
    let me = dir.join("bin").join("vabrik");
    // (it runs there already: the setup started it again)
    let runs = matches!(crate::boxunit::file(), Some((_, Some(t))) if crate::boxunit::runs(&t, &dir.join(install::DESK_EXE)));
    // the word for a terminal: here it is the only way in. (Another program of that name stays, and that is said)
    let bin = os::home().map(|h| h.join(".local/bin"));
    let link = listed && bin.as_ref().is_some_and(|b| match os::own_word(&b.join("vabrik"), &dir) {
        Ok(()) => true,
        Err(e) => {
            println!("{}", e);
            false
        }
    });
    let mut on = runs;
    if !runs && listed && yes("Run Vabrik all the time on this PC, also after a restart, so that your phone can reach it?") {
        println!();
        on = std::process::Command::new(&me).args(["box", "on"]).env("VABRIK_SETUP", "1").status().is_ok_and(|s| s.success());
    }
    let now = link && std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| Some(&d) == bin.as_ref()));
    let me = if now { "vabrik".to_string() } else { format!("\"{}\"", me.display()) };
    println!("\nWhat you can do now:\n\n{me}\n      starts a chat here in the terminal");
    if on {
        println!("{me} box sign-in claude\n      signs in to Claude (also codex, gemini or devin)\n{me} box phone\n      shows a code to pair your phone");
    } else {
        println!("{me} box on\n      runs Vabrik all the time, so that your phone can reach it");
    }
    if link && !now {
        println!("\nOnce you have signed in to this PC again, the word vabrik is enough.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_typed_folder() {
        let h = Some(Path::new("/home/a"));
        for (t, to) in [("", "/home/a/Vabrik"), ("  ", "/home/a/Vabrik"), ("~/x y", "/home/a/x y"), ("~", "/home/a"), (" /srv/v \n", "/srv/v"), ("~b/x", "~b/x")] {
            assert_eq!(typed(t, "/home/a/Vabrik", h), PathBuf::from(to), "{t:?}");
        }
    }
}
