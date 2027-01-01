// Search over Pi's session files: plain substring matching (never a regex), all words in one block, snippets with marks.
// Offsets (first, marks) are counted in chars; the lower-cased copy has exactly the same chars count as the original.
use crate::core::Shared;
use crate::util::{parse_iso_ms, str_of, text_of};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};

pub const MAX_HITS: usize = 200;

/// lower case that never changes the length, so offsets found in the copy are valid in the original
pub fn lower_keep(s: &str) -> Vec<char> {
    s.chars()
        .map(|c| {
            let mut l = c.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) if x.len_utf16() == c.len_utf16() => x,
                _ => c,
            }
        })
        .collect()
}

fn find(hay: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let last = hay.len() - needle.len();
    let mut i = from;
    while i <= last {
        if hay[i] == needle[0] && hay[i..i + needle.len()] == *needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub struct Block {
    pub kind: &'static str,
    pub text: String,
    pub sub: Option<u64>,
    pub tool_id: Option<Value>,
}

fn collect_strings(v: &Value, out: &mut Vec<String>, depth: usize) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Object(m) if depth < 6 => m.values().for_each(|x| collect_strings(x, out, depth + 1)),
        Value::Array(a) if depth < 6 => a.iter().for_each(|x| collect_strings(x, out, depth + 1)),
        _ => {}
    }
}

pub fn tool_call_text(name: &str, args: &Value) -> String {
    let mut parts = vec![name.to_string()];
    collect_strings(args, &mut parts, 0);
    parts.join("\n")
}

pub fn search_blocks(m: &Value) -> Vec<Block> {
    match m["role"].as_str() {
        Some("user") => vec![Block { kind: "you", text: crate::attach::split(&text_of(&m["content"])).0.to_string(), sub: None, tool_id: None }],
        Some("toolResult") => vec![Block { kind: "tool result", text: text_of(&m["content"]), sub: None, tool_id: Some(m["toolCallId"].clone()) }],
        _ => {
            let mut out = vec![];
            let (mut th, mut an) = (0u64, 0u64);
            let blocks = match m["content"].as_array() {
                Some(a) => a.clone(),
                None => vec![json!({"type": "text", "text": if m["content"].is_null() { String::new() } else { crate::util::js_string(&m["content"]) }})],
            };
            for b in &blocks {
                match b["type"].as_str() {
                    Some("thinking") => {
                        let t = str_of(b, "thinking");
                        if !t.is_empty() {
                            out.push(Block { kind: "thinking", text: t.into(), sub: Some(th), tool_id: None });
                            th += 1;
                        }
                    }
                    Some("toolCall") => out.push(Block { kind: "tool call", text: tool_call_text(str_of(b, "name"), &b["arguments"]), sub: None, tool_id: Some(b["id"].clone()) }),
                    _ => {
                        let t = str_of(b, "text");
                        if !t.is_empty() {
                            out.push(Block { kind: "answer", text: t.into(), sub: Some(an), tool_id: None });
                            an += 1;
                        }
                    }
                }
            }
            out
        }
    }
}

pub struct Match {
    pub low: Vec<char>,
    pub first: usize,
    pub first_len: usize,
    pub count: usize,
}

/// all words must occur in the block
pub fn match_block(text: &str, words: &[Vec<char>]) -> Option<Match> {
    let low = lower_keep(text);
    let (mut first, mut first_len, mut count) = (usize::MAX, 0, 0);
    for w in words {
        let mut i = find(&low, w, 0)?;
        if i < first {
            first = i;
            first_len = w.len();
        }
        loop {
            count += 1;
            match find(&low, w, i + w.len()) {
                Some(j) => i = j,
                None => break,
            }
        }
    }
    Some(Match { low, first, first_len, count })
}

/// snippet = 80 chars either side of the first hit, whitespace flattened, "…" where cut; marks merged
pub fn make_snippet(text: &str, mt: &Match, words: &[Vec<char>]) -> (String, Vec<[usize; 2]>) {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let a = mt.first.saturating_sub(80);
    let z = (mt.first + mt.first_len + 80).min(len);
    let pre = if a > 0 { 1 } else { 0 };
    let body: String = chars[a..z].iter().map(|c| if c.is_whitespace() { ' ' } else { *c }).collect();
    let lb = &mt.low[a..z];
    let mut raw: Vec<[usize; 2]> = vec![];
    for w in words {
        let mut i = find(lb, w, 0);
        while let Some(j) = i {
            raw.push([j, j + w.len()]);
            i = find(lb, w, j + w.len());
        }
    }
    raw.sort_by(|x, y| x[0].cmp(&y[0]).then(y[1].cmp(&x[1])));
    let mut marks: Vec<[usize; 2]> = vec![];
    for r in raw {
        match marks.last_mut() {
            Some(l) if r[0] <= l[1] => l[1] = l[1].max(r[1]),
            _ => marks.push(r),
        }
    }
    let marks = marks.into_iter().map(|m| [m[0] + pre, m[1] + pre]).collect();
    let mut snippet = String::new();
    if pre == 1 {
        snippet.push('…');
    }
    snippet.push_str(&body);
    if z < len {
        snippet.push('…');
    }
    (snippet, marks)
}

pub fn query_words(q: &str) -> Vec<Vec<char>> {
    let mut out: Vec<Vec<char>> = vec![];
    for w in q.split_whitespace() {
        let lw = lower_keep(w);
        if !out.contains(&lw) {
            out.push(lw);
        }
    }
    out
}

/// scan one session file; true when the hit cap was reached
pub fn search_file(sid: &str, title: &str, file: &str, words: &[Vec<char>], hits: &mut Vec<Value>) -> bool {
    scan(sid, title, file, words, hits, false)
}
/// ... for the newest places in it: past the cap the oldest one makes room
pub fn search_newest(sid: &str, file: &str, words: &[Vec<char>]) -> Vec<Value> {
    let mut hits = vec![];
    scan(sid, "", file, words, &mut hits, true);
    hits
}
fn scan(sid: &str, title: &str, file: &str, words: &[Vec<char>], hits: &mut Vec<Value>, newest: bool) -> bool {
    let Ok(f) = std::fs::File::open(file) else { return false };
    let mut rd = BufReader::new(f);
    let (mut ordinal, mut msg_ord) = (0u64, 0u64);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match rd.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&buf);
        if !line.contains("\"message\"") {
            continue;
        }
        let Ok(o) = serde_json::from_str::<Value>(line.trim_end_matches('\n')) else { continue };
        let m = &o["message"];
        if o["type"] != json!("message") || !m.is_object() {
            continue;
        }
        let role = str_of(m, "role");
        if !["user", "assistant", "toolResult"].contains(&role) {
            continue;
        }
        let ord = ordinal;
        ordinal += 1;
        let mo = if role == "toolResult" {
            Value::Null
        } else {
            msg_ord += 1;
            json!(msg_ord - 1)
        };
        let when = o["timestamp"].as_str().and_then(parse_iso_ms).map(|x| json!(x)).or_else(|| Some(m["timestamp"].clone()).filter(|x| x.is_number() && x.as_f64() != Some(0.0))).unwrap_or(Value::Null);
        for b in search_blocks(m) {
            let Some(mt) = match_block(&b.text, words) else { continue };
            if hits.len() >= MAX_HITS {
                if !newest {
                    return true;
                }
                hits.remove(0);
            }
            let (snippet, marks) = make_snippet(&b.text, &mt, words);
            hits.push(json!({"sid": sid, "title": title, "kind": b.kind, "ordinal": ord, "msgOrd": mo, "sub": b.sub,
                "toolId": b.tool_id.unwrap_or(Value::Null), "when": when, "snippet": snippet, "marks": marks, "matchCount": mt.count}));
        }
    }
    false
}

impl Shared {
    pub fn search(&self, q: &str, scope: &str, id: Option<&str>, archived: bool) -> Result<Value, String> {
        let q = q.trim();
        let n = q.encode_utf16().count();
        if n < 2 {
            return Err("query too short (minimum 2 characters)".into());
        }
        if n > 200 {
            return Err("query too long (maximum 200 characters)".into());
        }
        if scope != "session" && scope != "all" {
            return Err("scope must be \"session\" or \"all\"".into());
        }
        let words = query_words(q);
        let rows = self.list_sessions();
        let mut targets: Vec<Value> = if scope == "session" {
            vec![rows.into_iter().find(|r| Some(str_of(r, "id")) == id).ok_or(crate::chats::GONE)?]
        } else {
            rows.into_iter().filter(|r| archived || r["archived"] != json!(true)).collect()
        };
        targets.retain(|r| r["file"].as_str().map(|f| std::path::Path::new(f).exists()).unwrap_or(false));
        let mut hits = vec![];
        let mut truncated = false;
        for r in &targets {
            if search_file(str_of(r, "id"), str_of(r, "title"), str_of(r, "file"), &words, &mut hits) {
                truncated = true;
                break;
            }
        }
        let wv: Vec<String> = words.iter().map(|w| w.iter().collect()).collect();
        Ok(json!({"hits": hits, "truncated": truncated, "words": wv, "scanned": targets.len()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> String {
        let lines = [
            json!({"type": "session", "version": 3, "id": "s1", "timestamp": "2026-12-12T23:37:57.974Z", "cwd": "D:\\w"}),
            json!({"type": "message", "id": "m1", "timestamp": "2026-12-12T23:38:00.000Z", "message": {"role": "user", "content": "Find the Alpha beta <b>.*</b> please"}}),
            json!({"type": "message", "id": "m2", "message": {"role": "assistant", "timestamp": 1797000000000u64, "content": [
                {"type": "thinking", "thinking": "alpha thinking, then BETA"},
                {"type": "toolCall", "id": "call_1", "name": "bash", "arguments": {"command": "echo alpha-beta", "opts": {"deep": "beta deep"}}},
                {"type": "text", "text": "answer with alpha only"}]}}),
            json!({"type": "message", "id": "m3", "message": {"role": "toolResult", "toolCallId": "call_1", "toolName": "bash", "content": [{"type": "text", "text": "alpha-beta\u{2028}done"}]}}),
        ];
        let mut s: String = lines.iter().map(|l| l.to_string() + "\n").collect();
        s.push_str("{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"alpha beta half"); // half-written last line
        s
    }

    #[test]
    fn lower_keep_length() {
        let s = "AİBẞΣ";
        assert_eq!(lower_keep(s).len(), s.chars().count());
        assert_eq!(lower_keep("ABC").iter().collect::<String>(), "abc");
        assert_eq!(lower_keep("İ")[0], 'İ'); // lower-cases to two chars: kept
    }

    #[test]
    fn semantics() {
        let dir = std::env::temp_dir().join(format!("qd-search-{}", crate::util::rand_hex(4)));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("s.jsonl");
        std::fs::write(&f, fixture()).unwrap();
        let fs = f.to_string_lossy().into_owned();
        let run = |q: &str| {
            let mut hits = vec![];
            search_file("s1", "T", &fs, &query_words(q), &mut hits);
            hits
        };
        // all words in one block, case-insensitive
        let h = run("ALPHA beta");
        let kinds: Vec<&str> = h.iter().map(|x| x["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, vec!["you", "thinking", "tool call", "tool result"]);
        assert_eq!(h[0]["ordinal"], json!(0));
        assert_eq!(h[0]["msgOrd"], json!(0));
        assert_eq!(h[1]["msgOrd"], json!(1));
        assert_eq!(h[1]["sub"], json!(0));
        assert_eq!(h[2]["toolId"], json!("call_1"));
        assert_eq!(h[3]["toolId"], json!("call_1"));
        assert_eq!(h[3]["ordinal"], json!(2));
        assert_eq!(h[3]["msgOrd"], Value::Null);
        assert_eq!(h[0]["when"].as_u64(), parse_iso_ms("2026-12-12T23:38:00.000Z"));
        assert!(h[0]["when"].as_u64().unwrap() > 1_790_000_000_000);
        assert_eq!(h[1]["when"], json!(1797000000000u64));
        // snippet is plain text, marks cover exactly the words
        let sn = h[0]["snippet"].as_str().unwrap();
        let chars: Vec<char> = sn.chars().collect();
        for m in h[0]["marks"].as_array().unwrap() {
            let (a, z) = (m[0].as_u64().unwrap() as usize, m[1].as_u64().unwrap() as usize);
            let t: String = chars[a..z].iter().collect::<String>().to_lowercase();
            assert!(t == "alpha" || t == "beta", "{t}");
        }
        assert_eq!(h[2]["matchCount"], json!(3)); // alpha x1, beta x2 (args incl. nested)
        // regex/HTML characters are plain text
        assert_eq!(run("<b>.*</b>").len(), 1);
        assert_eq!(run(".*").len(), 1);
        // the U+2028 inside a JSON string does not split the line
        assert_eq!(run("done").len(), 1);
        // the half-written last line is skipped
        assert_eq!(run("half").len(), 0);
        // answer hit
        let a = run("only");
        assert_eq!(a.len(), 1);
        assert_eq!(a[0]["kind"], json!("answer"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snippet_window_and_merge() {
        let text = format!("{}needle Needle{}", "x ".repeat(100), " y".repeat(100));
        let words = query_words("needle");
        let mt = match_block(&text, &words).unwrap();
        let (s, marks) = make_snippet(&text, &mt, &words);
        assert!(s.starts_with('…') && s.ends_with('…'));
        assert_eq!(marks.len(), 2);
        let ch: Vec<char> = s.chars().collect();
        assert_eq!(ch[marks[0][0]..marks[0][1]].iter().collect::<String>(), "needle");
        assert_eq!(ch[marks[1][0]..marks[1][1]].iter().collect::<String>(), "Needle");
        // overlapping words merge into one mark
        let words = query_words("abc bcd");
        let mt = match_block("xabcdx", &words).unwrap();
        let (_, marks) = make_snippet("xabcdx", &mt, &words);
        assert_eq!(marks, vec![[1, 5]]);
    }

    #[test]
    fn cap_200() {
        let dir = std::env::temp_dir().join(format!("qd-cap-{}", crate::util::rand_hex(4)));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("s.jsonl");
        let mut s = String::new();
        for i in 0..250 {
            s.push_str(&json!({"type": "message", "message": {"role": "user", "content": format!("word {}", i)}}).to_string());
            s.push('\n');
        }
        std::fs::write(&f, s).unwrap();
        // (a phone shows the newest place)
        let new = search_newest("s", &f.to_string_lossy(), &query_words("word"));
        assert!(new.len() == MAX_HITS && new.last().unwrap()["snippet"].as_str().unwrap().contains("249"));
        let mut hits = vec![];
        let trunc = search_file("s", "t", &f.to_string_lossy(), &query_words("word"), &mut hits);
        assert!(trunc);
        assert_eq!(hits.len(), 200);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
