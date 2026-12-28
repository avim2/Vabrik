// Which part of a file a line stands in: the function or class in code, the section in a text with headings. For grep of a local model
// (extensions\search.ts): it says so beside each line that was found, and gives the part itself when that is asked for. Three quarters
// of what local models carried along in 450 test runs were files read whole, mostly to see one function of them.
//
// Like every tool it opens a file only through Here::file, which decides whether this model may read it. What is not code, has no
// headings or may not be read has no part, and the line stands alone.
use super::code::{lex::Lang, part_of};
use super::*;
use serde_json::json;

/// what search.ts asks for
pub const PARTS: &str = "toolbox_parts";
/// the largest file that is looked through, in bytes, and how many files in one answer
const LARGE: u64 = 4_000_000;
const FILES: usize = 200;
/// lines before and after a match that has no part, or stands in one that is too long to give
const ROUND: usize = 3;
const NEAR: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    /// first and last line, from 1
    pub from: usize,
    pub to: usize,
}

/// the sections of a text with headings (# to ######) that a line can stand in: each ends where one of its own rank or above begins
fn section(s: &str, line: usize) -> Option<Part> {
    let mut code = false;
    let mut heads: Vec<(usize, usize, String)> = vec![];
    for (i, l) in s.lines().enumerate() {
        if l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~") {
            code = !code;
        }
        let n = l.bytes().take_while(|b| *b == b'#').count();
        if !code && (1..=6).contains(&n) && l[n..].starts_with(' ') {
            heads.push((i + 1, n, l[n..].trim().trim_end_matches('#').trim().to_string()));
        }
    }
    let k = heads.iter().rposition(|h| h.0 <= line)?;
    let (from, rank, name) = heads[k].clone();
    let to = heads[k + 1..].iter().find(|h| h.1 <= rank).map_or(s.lines().count(), |h| h.0 - 1);
    Some(Part { name, from, to })
}
fn of(f: &Found, s: &str, lines: &[usize]) -> Vec<Option<Part>> {
    let e = ending(&f.path);
    match Lang::of(&e) {
        Some(l) => part_of(s, l, lines),
        None if ["md", "markdown"].contains(&e.as_str()) => lines.iter().map(|n| section(s, *n)).collect(),
        None => vec![None; lines.len()],
    }
}
fn text(s: &[&str], from: usize, to: usize) -> String {
    s[from.max(1) - 1..to.min(s.len())].iter().map(|l| l.trim_end_matches('\r').to_string() + "\n").collect()
}

/// `q`: {files: {name: [lines]}, whole}. Back: {parts: [{file, lines, name, from, to}], room, bare: the files that gave none} and, for `whole`, {text}
pub fn answer(q: &Value, h: &Here) -> Value {
    let (mut parts, mut out, mut left): (Vec<Value>, String, Vec<String>) = (vec![], String::new(), vec![]);
    // (files that give no part, being too large or too many: their lines are told all the same)
    let mut bare: Vec<&str> = vec![];
    let whole = q["whole"] == json!(true);
    for (n, (name, l)) in q["files"].as_object().into_iter().flatten().enumerate() {
        if n >= FILES || (h.stop)() {
            bare.push(name);
            continue;
        }
        let lines: Vec<usize> = l.as_array().into_iter().flatten().filter_map(|n| n.as_u64()).map(|n| n as usize).filter(|n| *n > 0).collect();
        let Ok(f) = (h.file)(name) else {
            bare.push(name);
            continue;
        };
        if lines.is_empty() || std::fs::metadata(&f.path).map_or(true, |m| m.len() > LARGE) {
            bare.push(name);
            continue;
        }
        let Ok(b) = opened::bytes(&f.path) else {
            bare.push(name);
            continue;
        };
        let s = crate::attach::decode(&b);
        // (a file nobody thought of costs its parts, not the search)
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| of(&f, &s, &lines))).unwrap_or_else(|_| vec![None; lines.len()]);
        let all: Vec<&str> = s.split('\n').collect();
        let mut done: Vec<(Option<Part>, Vec<usize>)> = vec![];
        for (n, p) in lines.iter().zip(got) {
            match done.iter_mut().find(|d| p.is_some() && d.0 == p) {
                Some(d) => d.1.push(*n),
                None => done.push((p, vec![*n])),
            }
        }
        let mut to = 0;
        for (p, l) in done {
            if let Some(p) = &p {
                parts.push(json!({"file": name, "lines": l, "name": code::one_line(&p.name, 80), "from": p.from, "to": p.to}));
            }
            if !whole || l[0] > all.len() {
                continue;
            }
            let title = |p: &Part| format!("{}, lines {}-{}, {}", name, p.from, p.to, code::one_line(&p.name, 80));
            let t = match &p {
                Some(p) if text(&all, p.from, p.to).chars().count() <= h.room / 2 => format!("{}:\n{}\n", title(p), text(&all, p.from, p.to)),
                // (too long to give: what is around the first match, and how to read the rest)
                Some(p) => {
                    let (a, b) = (l[0].saturating_sub(NEAR).max(p.from), (l[0] + NEAR).min(p.to));
                    format!("{} is long. Its lines {}-{} (matches in {}); for more use read with offset and limit:\n{}\n", title(p), a, b, l.iter().map(|n| n.to_string()).take(12).collect::<Vec<_>>().join(", "), text(&all, a, b))
                }
                // (lines close together are given once)
                None if l[0] <= to => continue,
                None => {
                    to = l[0] + ROUND;
                    format!("{}, lines {}-{}:\n{}\n", name, l[0].saturating_sub(ROUND).max(1), to.min(all.len()), text(&all, l[0].saturating_sub(ROUND), to))
                }
            };
            if out.chars().count() + t.chars().count() > h.room {
                left.push(p.as_ref().map_or(format!("{}, line {}", name, l[0]), title));
            } else {
                out += &t;
            }
        }
    }
    let mut v = json!({"parts": parts, "room": h.room, "bare": bare});
    if whole && !out.is_empty() {
        if !left.is_empty() {
            out += &format!("No room for {} more:\n{}", left.len(), left.iter().take(40).map(|l| format!("  {}\n", l)).collect::<String>());
        }
        v["text"] = json!(out.trim_end());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(dir: &Path, q: Value) -> Value {
        in_folder(&docs::sample::cfg(dir), dir, |h| as_model(h, 0, false, 3_000, |h| answer(&q, h)))
    }
    #[test]
    fn a_line_is_told_with_the_part_it_stands_in() {
        let d = test_dir("part");
        let long: String = (0..200).map(|i| format!("    let number_{} = {};\n", i, i)).collect();
        std::fs::write(d.join("a.rs"), format!("use x;\n\nstruct S;\nimpl S {{\n    fn one(&self) -> u8 {{\n        let mark = 1;\n        mark\n    }}\n}}\nfn far() {{\n{}}}\n", long)).unwrap();
        std::fs::write(d.join("b.md"), "# Top\nmark\n## Second\n```\n# not a heading\nmark\n```\n# Third\nmark\n").unwrap();
        std::fs::write(d.join("c.txt"), "a\nb\nc\nd\nmark\nf\ng\nh\ni\n").unwrap();
        let v = at(&d, json!({"files": {"a.rs": [1, 6, 7, 100], "b.md": [2, 6, 9], "c.txt": [5]}}));
        let l: Vec<String> = v["parts"].as_array().unwrap().iter().map(|p| format!("{} {} {}-{} {}", str_of(p, "file"), str_of(p, "name"), p["from"], p["to"], p["lines"])).collect();
        assert_eq!(l, ["a.rs S::one 5-8 [6,7]", "a.rs far 10-211 [100]", "b.md Top 1-7 [2]", "b.md Second 3-7 [6]", "b.md Third 8-9 [9]"]);
        assert!(v["text"].is_null() && v["room"] == json!(3000));
        // the part itself, as it stands in the file; one that is too long only around the match; a line without one with its neighbours
        let t = at(&d, json!({"files": {"a.rs": [6, 100], "c.txt": [5, 6]}, "whole": true}))["text"].as_str().unwrap().to_string();
        assert!(t.contains("a.rs, lines 5-8, S::one:\n    fn one(&self) -> u8 {\n        let mark = 1;\n        mark\n    }\n"), "{t}");
        assert!(t.contains("far is long. Its lines 80-120 (matches in 100)") && t.contains("number_89 = 89") && !t.contains("number_150"), "{t}");
        assert!(t.contains("c.txt, lines 2-8:\nb\nc\nd\nmark\nf\ng\nh") && t.matches("mark\n").count() == 2, "{t}");
        let _ = std::fs::remove_dir_all(d);
    }
    /// a file that is too large for parts, or one of very many, is named, so that its lines are told all the same (search.ts)
    #[test]
    fn what_gives_no_part_is_named() {
        let d = test_dir("part-bare");
        std::fs::write(d.join("big.rs"), format!("fn a() {{}}\n{}", "// x\n".repeat(900_000))).unwrap();
        std::fs::write(d.join("a.rs"), "fn a() {}\n").unwrap();
        let v = at(&d, json!({"files": {"big.rs": [1], "a.rs": [1], "../no.rs": [3]}, "whole": true}));
        let bare: Vec<&str> = v["bare"].as_array().unwrap().iter().filter_map(|b| b.as_str()).collect();
        assert!(bare == ["big.rs", "../no.rs"] && str_of(&v, "text").contains("a.rs, lines 1-"), "{v}");
        let many: serde_json::Map<String, Value> = (0..FILES + 5).map(|i| (format!("f{i:03}.rs"), json!([1]))).collect();
        assert_eq!(at(&d, json!({"files": many}))["bare"].as_array().unwrap().len(), FILES + 5);
        let _ = std::fs::remove_dir_all(d);
    }
    /// a file that is closed to the model has no part and gives no text, however it is asked for
    #[test]
    fn a_closed_file_gives_nothing() {
        let d = test_dir("part-shut");
        std::fs::create_dir_all(d.join("in")).unwrap();
        std::fs::write(d.join("out.rs"), "fn hidden() {\n    1;\n}\n").unwrap();
        std::fs::write(d.join("in/.env"), "KEY=1\n").unwrap();
        std::fs::write(d.join("in/a.rs"), "fn open() {\n    1;\n}\n").unwrap();
        let out = d.join("out.rs").to_string_lossy().into_owned();
        let v = at(&d.join("in"), json!({"files": {"../out.rs": [2], out: [2], ".env": [1], "a.rs": [2]}, "whole": true}));
        assert_eq!(v["parts"].as_array().unwrap().len(), 1, "{v}");
        let t = str_of(&v, "text");
        assert!(t.contains("fn open()") && !t.contains("hidden") && !t.contains("KEY"), "{t}");
        let _ = std::fs::remove_dir_all(d);
    }
}
