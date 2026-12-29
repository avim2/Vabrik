//! A change as git writes it, line by line with numbers: for the phone, the terminal and the PC that finds the line again by its place.
use serde_json::{Value, json};

#[derive(Debug, PartialEq, Clone)]
pub struct Row {
    /// its place in the text: how a device names it
    pub i: usize,
    /// '+', '-', ' ', or '~' for lines left out
    pub kind: char,
    pub no: u32,
    pub text: String,
}
/// the lines of one file's change, without git's own head
pub fn rows(diff: &str) -> Vec<Row> {
    let (mut out, mut old, mut new, mut left): (Vec<Row>, u32, u32, (u32, u32)) = (vec![], 0, 0, (0, 0));
    let span = |s: Option<&str>| -> Option<(u32, u32)> {
        let s = s?.get(1..)?;
        let (a, n) = s.split_once(',').unwrap_or((s, "1"));
        Some((a.parse().ok()?, n.parse().ok()?))
    };
    for (i, l) in diff.lines().enumerate() {
        // (the counts of a piece say which lines belong to it, so a removed "-- x" is no head)
        if left == (0, 0) {
            let mut w = l.strip_prefix("@@ ").into_iter().flat_map(|l| l.split(' '));
            if let (Some((o, on)), Some((n, nn))) = (span(w.next()), span(w.next())) {
                if !out.is_empty() {
                    out.push(Row { i, kind: '~', no: 0, text: String::new() });
                }
                (old, new, left) = (o, n, (on, nn));
            }
            continue;
        }
        let kind = l.chars().next().unwrap_or(' ');
        let no = match kind {
            '+' => {
                left.1 = left.1.saturating_sub(1);
                new += 1;
                new - 1
            }
            '-' => {
                left.0 = left.0.saturating_sub(1);
                old += 1;
                old - 1
            }
            '\\' => continue,
            _ => {
                left = (left.0.saturating_sub(1), left.1.saturating_sub(1));
                (old, new) = (old + 1, new + 1);
                new - 1
            }
        };
        out.push(Row { i, kind: if "+-".contains(kind) { kind } else { ' ' }, no, text: l.get(1..).unwrap_or("").to_string() });
    }
    out
}
/// how a device names a line that was chosen: its place, and a mark of its words, so that the PC notices when another line stands there by now
pub fn key(r: &Row) -> String {
    let mark = r.text.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    format!("say:{}:{:08x}", r.i, mark)
}
/// the line that such a name means
pub fn find(diff: &str, name: &str) -> Option<Row> {
    let i: usize = name.strip_prefix("say:")?.split_once(':')?.0.parse().ok()?;
    rows(diff).into_iter().find(|r| r.i == i && r.kind != '~' && key(r) == name)
}
/// what is asked when a line of such a change was chosen: words for it, as a line of a page of settings
pub fn about(change: &Value, key: &str) -> Option<Value> {
    let r = find(change["diff"].as_str()?, key)?;
    Some(json!({"k": "words", "key": key, "t": format!("Line {}", r.no), "say": r.text.trim(), "value": "", "max": 2000, "lines": 3}))
}

#[cfg(test)]
mod tests {
    use super::*;
    const D: &str = "diff --git a/a.txt b/a.txt\nindex 1..2 100644\n--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n one\n--- two\n+two!\n three\n@@ -9 +9,2 @@ fn x\n nine\n+ten\n\\ No newline at end of file\n";
    #[test]
    fn every_line_has_its_number_and_its_place() {
        let l: Vec<(usize, char, u32, String)> = rows(D).into_iter().map(|r| (r.i, r.kind, r.no, r.text)).collect();
        let w = |i, k, n, t: &str| (i, k, n, t.to_string());
        assert_eq!(l, [w(5, ' ', 1, "one"), w(6, '-', 2, "-- two"), w(7, '+', 2, "two!"), w(8, ' ', 3, "three"), w(9, '~', 0, ""), w(10, ' ', 9, "nine"), w(11, '+', 10, "ten")]);
    }
    #[test]
    fn a_chosen_line_is_asked_about_by_its_number() {
        let c = json!({"k": "diff", "diff": D});
        let k = key(&rows(D)[2]);
        let a = about(&c, &k).unwrap();
        assert_eq!((a["t"].as_str(), a["say"].as_str(), a["key"].as_str()), (Some("Line 2"), Some("two!"), Some(k.as_str())));
        assert!(about(&c, "say:4").is_none() && about(&c, "say:9:811c9dc5").is_none() && about(&c, "other").is_none());
        // another line stands at that place by now
        assert!(find(&D.replace("two!", "2"), &k).is_none());
    }
}
