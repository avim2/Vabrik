// What is named in a message with a sign in front: @ a file, a folder or another chat, $ a skill. Reading such words, and the files of a
// folder in the order in which they fit. The terminal version uses the same file, so it needs nothing of Vabrik (shorts.rs has the rest).
use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

/// a chat is named by its title, behind this
#[allow(dead_code)]
pub const CHAT: &str = "Chat: ";
/// "# The shop is called Birch": a line to remember, and no message
pub fn to_keep(t: &str) -> Option<&str> {
    let t = t.trim();
    t.strip_prefix("# ").map(str::trim).filter(|x| !x.is_empty() && !t.contains('\n'))
}

/// what stands behind a sign in a message: a word, or words in quotation marks
pub fn names(t: &str, sign: char) -> Vec<String> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = t[from..].find(sign).map(|i| i + from) {
        let alone = t[..i].chars().next_back().is_none_or(char::is_whitespace);
        let r = &t[i + sign.len_utf8()..];
        let w = match r.strip_prefix('"') {
            Some(q) => q.split('"').next().unwrap_or("").to_string(),
            None => r.split_whitespace().next().unwrap_or("").to_string(),
        };
        from = i + sign.len_utf8() + w.len();
        if alone && !w.is_empty() {
            out.push(w);
        }
    }
    out
}
/// the word that is being written there: where its sign stands, and what is behind it (of one in quotation marks, all of it so far)
#[allow(dead_code)]
pub fn word_at(t: &str, at: usize, sign: char) -> Option<(usize, &str)> {
    let t = t.get(..at)?;
    let open = format!("{}\"", sign);
    if let Some(a) = t.rfind(&open).filter(|a| t[..*a].chars().next_back().is_none_or(char::is_whitespace)) {
        let w = &t[a + open.len()..];
        if !w.contains(['"', '\n']) {
            return Some((a, w));
        }
    }
    let a = t.rfind(char::is_whitespace).map_or(0, |i| i + t[i..].chars().next().map_or(1, char::len_utf8));
    t[a..].strip_prefix(sign).filter(|w| !w.starts_with('"')).map(|w| (a, w))
}
/// ... as it is written into the message
#[allow(dead_code)]
pub fn put(sign: char, name: &str) -> String {
    if name.contains(' ') { format!("{}\"{}\"", sign, name) } else { format!("{}{}", sign, name) }
}
/// the files under a folder, the near ones first. What tools made (.git, node_modules, target) is left out
pub fn files_of(d: Option<&Path>) -> Vec<String> {
    let Some(root) = d else { return vec![] };
    let mut out = vec![];
    let mut next = VecDeque::from([root.to_path_buf()]);
    let end = Instant::now() + Duration::from_millis(400);
    while let Some(d) = next.pop_front() {
        let mut l: Vec<_> = std::fs::read_dir(&d).into_iter().flatten().flatten().collect();
        l.sort_by_key(|e| e.file_name());
        for e in l {
            let n = e.file_name().to_string_lossy().into_owned();
            let Ok(t) = e.file_type() else { continue };
            if n.starts_with('.') && n != ".github" || matches!(n.as_str(), "node_modules" | "target" | "__pycache__" | "dist" | "build" | "venv") && t.is_dir() || t.is_symlink() {
                continue;
            }
            let p = e.path();
            let Ok(r) = p.strip_prefix(root) else { continue };
            let r = r.to_string_lossy().replace('\\', "/");
            if t.is_dir() {
                out.push(format!("{}/", r));
                next.push_back(p);
            } else {
                out.push(r);
            }
        }
        if out.len() > 20_000 || Instant::now() > end {
            break;
        }
    }
    out
}
/// how well a file fits what was written; the least is the best
pub fn rank(f: &str, w: &str) -> Option<usize> {
    if w.is_empty() {
        return Some(f.matches('/').count());
    }
    let name = f.trim_end_matches('/').rsplit('/').next().unwrap_or(f);
    if name.starts_with(w) || f.starts_with(w) {
        return Some(0);
    }
    if name.contains(w) {
        return Some(1);
    }
    if f.contains(w) {
        return Some(2);
    }
    // (letters in their order, as "smd" finds src/md.rs)
    let mut c = f.chars();
    w.chars().all(|x| c.any(|y| x == y)).then_some(3)
}
/// the files that fit best
pub fn best(l: &[String], w: &str, n: usize) -> Vec<String> {
    let w = w.trim_start_matches('"').replace('\\', "/").to_lowercase();
    let mut l: Vec<(usize, &String)> = l.iter().filter_map(|f| rank(&f.to_lowercase(), &w).map(|r| (r, f))).collect();
    l.sort_by_key(|x| (x.0, x.1.len()));
    l.into_iter().take(n).map(|x| x.1.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_word_with_a_sign_is_found() {
        assert_eq!(names("see @src/a.rs and @\"my file.txt\", not a@b", '@'), ["src/a.rs", "my file.txt"]);
        assert_eq!(names("$tidy this for $5", '$'), ["tidy", "5"]);
        assert_eq!(word_at("look at @src/ma", 15, '@'), Some((8, "src/ma")));
        assert_eq!(word_at("look at @src/ma now", 15, '@'), Some((8, "src/ma")));
        assert_eq!(word_at("a@b", 3, '@'), None);
        assert_eq!(word_at("@\"Chat: The big", 15, '@'), Some((0, "Chat: The big")));
        assert_eq!(word_at("@\"one two\" and", 14, '@'), None);
        assert_eq!(word_at("\u{e4} @x", 5, '@'), Some((3, "x")));
        assert_eq!((put('@', "a b"), put('@', "ab")), ("@\"a b\"".into(), "@ab".into()));
    }
    #[test]
    fn the_nearest_file_comes_first() {
        let l: Vec<String> = ["README.md", "src/", "src/main.rs", "src/ui/mod.rs", "docs/main.txt"].map(String::from).to_vec();
        assert_eq!(best(&l, "main", 9), ["src/main.rs", "docs/main.txt"]);
        assert_eq!(best(&l, "", 2), ["README.md", "src/"].map(String::from));
        assert_eq!(best(&l, "smod", 9), ["src/ui/mod.rs"]);
    }
}
