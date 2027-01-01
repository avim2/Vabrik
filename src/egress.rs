// Egress view. Every send to a cloud provider (Claude through
// the Claude Code CLI, Gemini through the Antigravity CLI) is checked here BEFORE it goes out and logged: time, provider,
// model, role, size, the exact text, and the files it carries (path, SHA-256, size; the file text is kept so the owner can
// read what left even after the file changed).
//
// How a send reaches this file:
//   - a turn's prompt (and the standing instructions when they change): the adapter asks Vabrik first with an
//     "H1SEND:" input request and waits for the answer (claude-rpc.mjs, gemini-rpc.mjs);
//   - a file a Gemini role wants to read: the gate (gemini-gate.mjs) asks the adapter, the adapter asks Vabrik;
//   - a Vabrik tool result going back to a cloud architect, dispatcher or sub-agent (a sub-agent's report can carry
//     what a local model read): checked in Rust before the answer is written (projects.rs odtool_request);
//   - Claude's own tool results (Read, Grep, a command's output) are sent by the CLI itself: Vabrik cannot hold them,
//     so it scans the role's folder before every Claude turn and denies Read on every file with an unresolved hit (the
//     turn's --disallowedTools and the approve tool), and logs each tool result after the fact ("seen after send" when the
//     scan finds something there, which should not happen for a file it withheld).
//
// The secrets scan: API keys and tokens of common formats, private key blocks, .env-style KEY=secret lines, high-entropy
// strings above a threshold, and files named like secrets. A hit blocks that send and raises a card (Keep blocked / Allow
// once / False positive for this project): the owner sees the rule and a masked match, never the secret itself. A false
// positive is remembered per project by a fingerprint (a hash of the rule and the matched text), never the text.
//
// The per-provider off switch (per project) cuts a provider at once: its running turns are stopped (the adapter kills the
// CLI), its sub-agents end "stopped", no new child starts, and every later send is refused here.
use crate::core::{LiveKind, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

pub const PROVIDERS: [&str; 5] = crate::projects::CLOUD_PROVIDERS;
const FILE_MAX: u64 = 2 * 1024 * 1024;
const TEXT_KEEP: usize = 200_000;
const KEEP_ENTRIES: usize = 2000;
const SCAN_FILES_MAX: usize = 4000;
/// what a waiting secrets card hears when its child is being stopped (nobody answered it)
const STOPPED: &str = "stopped";
/// the high-entropy rule: Shannon entropy per character at least this (and 85% of what the length allows)
pub const ENTROPY_DEFAULT: f64 = 4.3;

// ---------------------------------------------------------------- SHA-256 (no crate: Vabrik builds offline)
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) = (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{:08x}", x)).collect()
}

// ---------------------------------------------------------------- the secrets scan (pure, unit-tested)
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub rule: &'static str,
    pub label: &'static str,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    /// the matched text (never stored or shown: only its mask and fingerprint leave this module)
    pub text: String,
}

/// a masked form the owner can recognise without the secret showing: the first 4 and last 2 characters
pub fn mask(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= 8 {
        return format!("{}{}", c.first().map(|x| x.to_string()).unwrap_or_default(), "•".repeat(c.len().saturating_sub(1).min(6)));
    }
    let mid = (c.len() - 6).min(12);
    format!("{}{}{}", c[..4].iter().collect::<String>(), "•".repeat(mid), c[c.len() - 2..].iter().collect::<String>())
}
/// the project's false-positive key for a hit: a hash of the rule and the matched text (the text itself is never kept)
pub fn fingerprint(rule: &str, text: &str) -> String {
    sha256_hex(format!("{}:{}", rule, text).as_bytes())[..20].to_string()
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
/// what scan_text misses in words that were read from a picture: text recognition puts spaces into a long key, breaks it at the
/// end of a line, misreads a letter of it, and leaves out the dashes round a key block. So a piece that begins like a key is put
/// together with what follows it, and may be shorter than the key itself. (A misread beginning is still missed.) A table is written
/// row by row (media.rs), and a long key in a narrow cell goes on in the row below: so each column is looked through as well
pub fn scan_picture(words: &str) -> Vec<Hit> {
    let mut out = scan_pieces(words);
    let lines: Vec<&str> = words.lines().collect();
    let mut from = 0;
    while from < lines.len() {
        let n = lines[from..].iter().take_while(|l| l.contains('|')).count();
        let rows: Vec<Vec<&str>> = lines[from..from + n].iter().map(|l| l.split('|').map(str::trim).collect()).collect();
        // (no picture has a hundred columns, a file of somebody else's may)
        for c in 0..rows.iter().map(|r| r.len()).max().unwrap_or(0).min(100) {
            let col = rows.iter().map(|r| r.get(c).copied().unwrap_or("")).collect::<Vec<_>>().join("\n");
            for mut h in scan_pieces(&col) {
                h.line += from;
                if !out.iter().any(|o| o.rule == h.rule && o.line == h.line) {
                    out.push(h);
                }
            }
        }
        from += n.max(1);
    }
    out
}
fn scan_pieces(words: &str) -> Vec<Hit> {
    const LIKE: [(&str, &str, &str); 20] = [
        ("AKIA", "aws-access-key", "AWS access key id"), ("ASIA", "aws-access-key", "AWS access key id"),
        ("ghp_", "github-token", "GitHub token"), ("gho_", "github-token", "GitHub token"), ("ghu_", "github-token", "GitHub token"), ("ghs_", "github-token", "GitHub token"), ("ghr_", "github-token", "GitHub token"), ("github_pat_", "github-token", "GitHub token"),
        ("glpat-", "gitlab-token", "GitLab token"), ("xoxb-", "slack-token", "Slack token"), ("xoxp-", "slack-token", "Slack token"),
        ("AIza", "google-api-key", "Google API key"), ("sk-ant-", "anthropic-key", "Anthropic API key"), ("sk-", "openai-key", "OpenAI-style secret key"),
        ("sk_live_", "stripe-key", "Stripe secret key"), ("rk_live_", "stripe-key", "Stripe secret key"), ("sk_test_", "stripe-key", "Stripe secret key"),
        ("hf_", "huggingface-token", "Hugging Face token"), ("npm_", "npm-token", "npm token"), ("eyJ", "jwt", "JSON Web Token"),
    ];
    let mut out: Vec<Hit> = vec![];
    let (t, mut line, mut at) = (words.as_bytes(), 1, 0);
    while at < t.len() {
        let from = at;
        at += 1;
        if t[from] == b'\n' {
            line += 1;
        }
        if !words.is_char_boundary(from) || from > 0 && is_word(t[from - 1]) {
            continue;
        }
        let Some((p, rule, label)) = LIKE.iter().find(|l| words[from..].starts_with(l.0)) else { continue };
        let (mut key, mut end) = (p.to_string(), from + p.len());
        while end < t.len() && key.len() < 200 && (token_cs(t[end]) || t[end] == b'.' && *rule == "jwt" || matches!(t[end], b' ' | b'\r' | b'\n' | b'|')) {
            if !t[end].is_ascii_whitespace() && t[end] != b'|' {
                key.push(t[end] as char);
            }
            end += 1;
        }
        // (a word of a sentence has no digit among its letters and no large letters inside, a piece of a key has; an AWS id is all
        // large letters and digits)
        let rest = &key[p.len()..];
        let odd = |w: &str| {
            let b = w.as_bytes();
            let (letter, digit) = (b.iter().any(|c| c.is_ascii_alphabetic()), b.iter().any(|c| c.is_ascii_digit()));
            w.len() >= 4 && letter && (digit || b.windows(2).filter(|c| c[0].is_ascii_lowercase() && c[1].is_ascii_uppercase()).count() >= 2)
        };
        let is = if *rule == "aws-access-key" { rest.len() >= 12 && rest.bytes().take(12).all(upper_digit) } else { rest.len() >= 16 && words[from + p.len()..end].split(|c: char| c.is_ascii_whitespace() || c == '|').filter(|w| !w.is_empty()).take(2).any(odd) };
        if is {
            out.push(Hit { rule, label, start: from, end, line, text: key });
            // (only the beginning is passed over: where a key ends is not known, and the next one may stand in what follows)
            at = from + p.len();
        }
    }
    for (i, l) in words.lines().enumerate() {
        let big = l.to_uppercase();
        if big.contains("BEGIN") && big.contains("PRIVATE KEY") {
            out.push(Hit { rule: "private-key", label: "private key block", start: 0, end: 0, line: i + 1, text: l.trim().to_string() });
        }
    }
    out
}
fn token_cs(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}
fn alnum(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}
fn upper_digit(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit()
}

/// prefix + a run of `cs` characters of at least `min` (and at most `max`, else no hit); the prefix starts a word
fn prefixed(t: &[u8], out: &mut Vec<(usize, usize, &'static str, &'static str)>, prefix: &str, cs: fn(u8) -> bool, min: usize, max: usize, rule: &'static str, label: &'static str) {
    let p = prefix.as_bytes();
    let mut i = 0;
    while i + p.len() <= t.len() {
        if &t[i..i + p.len()] == p && (i == 0 || !is_word(t[i - 1])) {
            let mut j = i + p.len();
            while j < t.len() && cs(t[j]) {
                j += 1;
            }
            let n = j - i - p.len();
            if n >= min && n <= max {
                out.push((i, j, rule, label));
                i = j;
                continue;
            }
        }
        i += 1;
    }
}

const PLACEHOLDER: [&str; 19] = ["changeme", "change_me", "example", "your", "xxxx", "<", ">", "${", "{{", "%(", "placeholder", "dummy", "redacted", "****", "todo", "replace", "secret_here", "insert", "...."];
const SECRET_PARTS: [&str; 13] = ["KEY", "APIKEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "PWD", "PASS", "CREDENTIAL", "CREDENTIALS", "AUTH", "PASSWORT", "KENNWORT"];
/// words that stand for a password in an example, and those every trial database has
const NO_PASSWORDS: [&str; 16] = ["password", "passwd", "passwort", "kennwort", "pass", "pwd", "secret", "token", "user", "username", "root", "admin", "test", "guest", "postgres", "mysql"];

/// a .env / YAML / INI style line `NAME=value` or `name: value` whose name says it holds a secret and whose value looks real
fn env_line(line: &str) -> Option<(usize, usize)> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    if line[i..].starts_with("export ") {
        i += 7;
    }
    let ks = i;
    while i < b.len() && (is_word(b[i]) || b[i] == b'.' || b[i] == b'-') {
        i += 1;
    }
    let key = &line[ks..i];
    if key.is_empty() || !key.as_bytes()[0].is_ascii_alphabetic() && key.as_bytes()[0] != b'_' {
        return None;
    }
    // quoted JSON keys: "api_key": "..."
    let mut j = i;
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t' || b[j] == b'"' || b[j] == b'\'') {
        j += 1;
    }
    if j >= b.len() || (b[j] != b'=' && b[j] != b':') {
        return None;
    }
    j += 1;
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t' || b[j] == b'"' || b[j] == b'\'') {
        j += 1;
    }
    let vs = j;
    while j < b.len() && !matches!(b[j], b' ' | b'\t' | b'"' | b'\'' | b'#' | b',' | b';') {
        j += 1;
    }
    let val = &line[vs..j];
    let up = key.to_uppercase();
    let parts: Vec<&str> = up.split(['_', '.', '-']).filter(|s| !s.is_empty()).collect();
    let named = parts.iter().any(|p| SECRET_PARTS.contains(p) || p.ends_with("KEY") || p.ends_with("TOKEN") || p.ends_with("SECRET") || p.ends_with("PASSWORD") || p.ends_with("PASSWORT"));
    if !named || parts.last().map(|p| ["FILE", "PATH", "DIR", "URL", "NAME", "ID", "TYPE", "LENGTH", "SIZE", "HEADER", "FIELD", "ENV", "VAR"].contains(p)).unwrap_or(false) {
        return None;
    }
    if val.chars().count() < 8 {
        return None;
    }
    let low = val.to_lowercase();
    if PLACEHOLDER.iter().any(|p| low.contains(p)) || val.contains('(') || val.chars().all(|c| c == val.chars().next().unwrap_or(' ')) {
        return None;
    }
    // a reference to another value (process.env.X, settings.key, $VAR), not a value
    if val.starts_with('$') || val.starts_with('%') || (val.contains('.') && val.split('.').all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && s.chars().next().map(|c| c.is_ascii_alphabetic() || c == '_').unwrap_or(false))) {
        return None;
    }
    if ["true", "false", "null", "none", "required", "optional", "string", "number", "boolean", "undefined"].contains(&low.as_str()) {
        return None;
    }
    if !val.chars().any(|c| c.is_ascii_digit()) && val.chars().count() < 12 {
        return None;
    }
    Some((vs, j))
}

/// `"password": "..."` as JSON has it, also many in one line: where each value is. A name that only says key or token counts when its value is not made of words
fn json_keys(line: &str) -> Vec<(usize, usize)> {
    let b = line.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'"' {
            i += 1;
            continue;
        }
        let from = i + 1;
        let end = from + b[from..].iter().take(80).take_while(|c| is_word(**c) || matches!(c, b'.' | b'-')).count();
        i = from;
        let rest = line.get(end..).and_then(|r| r.strip_prefix('"')).map(str::trim_start);
        if end == from || !rest.is_some_and(|r| r.starts_with(':') && r[1..].trim_start().starts_with('"')) {
            continue;
        }
        i = end + 1;
        let name = line[from..end].to_uppercase();
        let grave = ["PASS", "PWD", "SECRET", "CREDENTIAL", "KENNWORT"].iter().any(|w| name.contains(w));
        if let Some((s, e)) = env_line(&line[from..]).filter(|_| name != "KEY") {
            let v = &line[from + s..from + e];
            if grave || worded(v) < 0.7 && v.bytes().any(|c| c.is_ascii_digit()) {
                out.push((from + s, from + e));
            }
            i = from + e;
        }
    }
    out
}
fn no_password(p: &str) -> bool {
    let low = p.to_lowercase();
    p.chars().count() < 6 || NO_PASSWORDS.contains(&low.as_str()) || PLACEHOLDER.iter().any(|x| low.contains(x)) || p.starts_with(['$', '%', '{', '[', ':']) || p.chars().all(|c| p.starts_with(c))
}
/// the password in an address: scheme://name:password@host, or a pass alone before the host of a place for repositories
fn in_addresses(text: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for (i, _) in text.match_indices("://") {
        let from = i + 3;
        let end = text[from..].bytes().take(600).position(|c| c <= b' ' || matches!(c, b'/' | b'"' | b'\'' | b'`' | b'<' | b'>' | b'(' | b')' | b'?' | b'#' | b',' | b'\\')).map_or_else(|| text.len().min(from + 600), |n| from + n);
        let Some(who) = text.get(from..end).and_then(|a| a.rsplit_once('@')) else { continue };
        let (at, p) = match who.0.split_once(':') {
            Some((n, p)) if p != n => (from + n.len() + 1, p),
            None if who.0.len() >= 20 && who.0.bytes().any(|c| c.is_ascii_digit()) && ["github.com", "gitlab.com", "bitbucket.org"].contains(&who.1) => (from, who.0),
            _ => continue,
        };
        if !no_password(p) {
            out.push((at, at + p.len()));
        }
    }
    out
}
/// what a line sends to sign in with: `Authorization: Basic ...`, `Bearer ...`, and `login x password y` of a .netrc
fn signs_in(line: &str) -> Vec<(usize, usize)> {
    let low = line.to_ascii_lowercase();
    let mut out = vec![];
    for (w, least, i) in [("bearer ", 20), ("basic ", 12)].into_iter().flat_map(|(w, n)| low.match_indices(w).map(move |(i, _)| (w, n, i))) {
        if i > 0 && is_word(low.as_bytes()[i - 1]) {
            continue;
        }
        let s = i + w.len();
        let e = s + line.as_bytes()[s..].iter().take_while(|c| c.is_ascii_alphanumeric() || b"-._~+/=".contains(c)).count();
        let t = &line[s..e];
        let real = if w == "basic " {
            low[..i].contains("authorization") && crate::prints::unbase64(t).and_then(|b| String::from_utf8(b).ok()).is_some_and(|x| x.split_once(':').is_some_and(|(_, p)| !no_password(p)))
        } else {
            t.bytes().any(|c| c.is_ascii_digit()) && worded(t) < 0.7 && !no_password(t)
        };
        if t.len() >= least && real {
            out.push((s, e));
        }
    }
    // (four words in a row, and the last one no word of a sentence)
    let w: Vec<&str> = if low.contains("login ") { line.split_whitespace().take(12).collect() } else { vec![] };
    for l in w.windows(4).filter(|l| l[0] == "login" && l[2] == "password" && (w[0] == "machine" || l[3].bytes().any(|c| c.is_ascii_digit())) && !no_password(l[3])) {
        let s = l[3].as_ptr() as usize - line.as_ptr() as usize;
        out.push((s, s + l[3].len()));
    }
    out
}

/// Shannon entropy per character
pub fn entropy(s: &str) -> f64 {
    let mut m: HashMap<char, usize> = HashMap::new();
    let n = s.chars().count();
    if n == 0 {
        return 0.0;
    }
    for c in s.chars() {
        *m.entry(c).or_insert(0) += 1;
    }
    m.values().map(|&k| {
        let p = k as f64 / n as f64;
        -p * p.log2()
    }).sum()
}

/// words that stand before a checksum, a public key or a number of a thing, never before a secret ("integrity": "...", etag: ...)
const SUMS: [&str; 20] = ["pubkey", "publickey", "public_key", "public-key", "integrity", "digest", "checksum", "checksums", "shasum", "sha1", "sha256", "sha384", "sha512", "md5", "h1", "etag", "node_id", "content-md5", "x-github-request-id", "x-ms-request-id"];
/// where GitHub keeps what everybody may download: the long tail of such an address is a ticket for that one file, good for minutes
const OPEN_HOSTS: [&str; 4] = ["https://release-assets.githubusercontent.com/", "https://objects.githubusercontent.com/", "https://objects-origin.githubusercontent.com/", "https://github-releases.githubusercontent.com/"];
/// the share of a long word that is made of words: small letters in threes or more (a capital may lead them), capitals in fours,
/// with a vowel among them, or digits in fours. Of random keys of 24 letters 3 in 1000 look like that, of 32 less than 1
fn worded(t: &str) -> f64 {
    let (b, mut i, mut n) = (t.as_bytes(), 0, 0);
    let run = |from: usize, is: fn(&u8) -> bool| b[from..].iter().take_while(|c| is(c)).count();
    while i < b.len() {
        let (small, big, num) = (run(i, u8::is_ascii_lowercase), run(i, u8::is_ascii_uppercase), run(i, u8::is_ascii_digit));
        let lead = if big == 1 { run(i + 1, u8::is_ascii_lowercase) } else { 0 };
        let (len, least) = if lead >= 3 { (lead + 1, 4) } else if small > 0 { (small, 3) } else if big > 1 && run(i + big, u8::is_ascii_lowercase) >= 3 { (big - 1, 4) } else if big > 0 { (big, 4) } else { (num.max(1), 4) };
        let vowel = b[i..i + len].iter().any(|c| b"aeiouy".contains(&c.to_ascii_lowercase()));
        if len >= least && (vowel || num >= 4) {
            n += len;
        }
        i += len;
    }
    n as f64 / b.len().max(1) as f64
}
/// a name as code has it, from its first letter to its last: words of three letters or more, each with a capital in front and a vowel in it,
/// and at most two small numbers (StringNewWithUtf8CharsAndLen2). Of random keys of 24 letters less than 1 in 100,000 looks like that
fn a_name(t: &str) -> bool {
    let (b, mut i, mut numbers) = (t.as_bytes(), 0, 0);
    while i < b.len() {
        let small = b[i + 1..].iter().take_while(|c| c.is_ascii_lowercase()).count();
        let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if (b[i].is_ascii_uppercase() || i == 0 && b[i].is_ascii_lowercase()) && small >= 2 && b[i..=i + small].iter().any(|c| b"aeiouy".contains(&c.to_ascii_lowercase())) {
            i += small + 1;
        } else if i > 0 && (1..=2).contains(&digits) && numbers < 2 {
            numbers += 1;
            i += digits;
        } else {
            return false;
        }
    }
    true
}
/// the last stretch of a text: what stands before a word says what it is, and a file of a few MB in one line is not read again for
/// every word in it
fn near(t: &str) -> &str {
    let mut i = t.len().saturating_sub(8_192);
    while !t.is_char_boundary(i) {
        i += 1;
    }
    &t[i..]
}
/// what follows the last letter for which `is` holds
fn after(t: &str, is: impl Fn(char) -> bool) -> &str {
    t.char_indices().rev().find(|(_, c)| is(*c)).map_or(t, |(i, c)| &t[i + c.len_utf8()..])
}
/// is this inside the address of a download from GitHub's own store?
fn open_download(before: &str) -> bool {
    let a = after(near(before), |c| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '(' | '`'));
    OPEN_HOSTS.iter().any(|h| a.starts_with(h))
}
/// a long mixed word that is no key: a checksum, a public key, a name made of words, what a compiler makes of a name
fn harmless(before: &str, t: &str) -> bool {
    if ["_ZN", "_ZS", "_ZT", "_ZL", "_RNv", "_RIN", "_RNC", "sha1-", "sha256-", "sha384-", "sha512-"].iter().any(|p| t.starts_with(p)) || worded(t) >= 0.7 || a_name(t) || open_download(before) {
        return true;
    }
    let up = near(before);
    let line = after(up, |c| c == '\n');
    let own = |c: char| matches!(c, ' ' | '\t' | '"' | '\'' | ':' | '=' | '/');
    let told = line.trim_end_matches(own);
    if t.starts_with("AAAA") && ["ssh-ed25519", "ssh-rsa", "ecdsa-sha2-nistp256", "ecdsa-sha2-nistp384", "ecdsa-sha2-nistp521"].iter().any(|k| told.ends_with(k)) {
        return true;
    }
    // (the word has to stand right before it: `"integrity": "`, `h1:`, `ETag: W/"`)
    let told = told.strip_suffix(": W").or(told.strip_suffix("=W")).unwrap_or(told).trim_end_matches(own);
    let word = after(told, |c| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
    if told.len() < line.len() && SUMS.contains(&word.to_ascii_lowercase().as_str()) {
        return true;
    }
    // a line of a certificate or a public key: only the block of a private one is a secret (and has its own rule)
    up.rfind("-----BEGIN ").is_some_and(|b| {
        let mut l = up[b..].lines();
        let head = l.next().unwrap_or("").trim_end();
        head.ends_with("-----") && !head.contains("PRIVATE") && ["CERTIFICATE", "PUBLIC KEY", "PGP SIGNATURE", "SSH SIGNATURE"].iter().any(|k| head.contains(k)) && l.all(|x| x.trim().bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')))
    })
}

/// every secret-looking thing in a text (rules first, then high entropy outside them), in order
pub fn scan_text(text: &str, entropy_min: f64) -> Vec<Hit> {
    let t = text.as_bytes();
    let mut raw: Vec<(usize, usize, &'static str, &'static str)> = vec![];
    for p in ["AKIA", "ASIA", "AGPA", "AIDA", "AROA", "ANPA"] {
        prefixed(t, &mut raw, p, upper_digit, 16, 16, "aws-access-key", "AWS access key id");
    }
    for p in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
        prefixed(t, &mut raw, p, alnum, 30, 255, "github-token", "GitHub token");
    }
    prefixed(t, &mut raw, "github_pat_", |b| alnum(b) || b == b'_', 40, 255, "github-token", "GitHub token");
    prefixed(t, &mut raw, "glpat-", token_cs, 20, 255, "gitlab-token", "GitLab token");
    for p in ["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-"] {
        prefixed(t, &mut raw, p, |b| alnum(b) || b == b'-', 10, 255, "slack-token", "Slack token");
    }
    prefixed(t, &mut raw, "AIza", token_cs, 35, 35, "google-api-key", "Google API key");
    prefixed(t, &mut raw, "sk-ant-", token_cs, 20, 400, "anthropic-key", "Anthropic API key");
    prefixed(t, &mut raw, "sk-", token_cs, 20, 400, "openai-key", "OpenAI-style secret key");
    for p in ["sk_live_", "rk_live_", "sk_test_"] {
        prefixed(t, &mut raw, p, alnum, 16, 255, "stripe-key", "Stripe secret key");
    }
    prefixed(t, &mut raw, "hf_", alnum, 30, 255, "huggingface-token", "Hugging Face token");
    prefixed(t, &mut raw, "npm_", alnum, 36, 36, "npm-token", "npm token");
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    for p in ["dop_v1_", "doo_v1_", "dor_v1_"] {
        prefixed(t, &mut raw, p, hex, 64, 64, "digitalocean-token", "DigitalOcean token");
    }
    for p in ["shpat_", "shpca_", "shppa_", "shpss_"] {
        prefixed(t, &mut raw, p, |b| b.is_ascii_hexdigit(), 32, 32, "shopify-token", "Shopify token");
    }
    prefixed(t, &mut raw, "xkeysib-", token_cs, 60, 255, "brevo-key", "Brevo API key");
    prefixed(t, &mut raw, "SK", hex, 32, 32, "twilio-key", "Twilio API key");
    for (a, b) in in_addresses(text) {
        raw.push((a, b, "url-password", "password in an address"));
    }
    // JWT: three base64url parts
    let mut i = 0;
    while i + 3 < t.len() {
        if &t[i..i + 3] == b"eyJ" && (i == 0 || !is_word(t[i - 1])) {
            let mut j = i;
            let mut parts = 0;
            let mut ok = true;
            loop {
                let s = j;
                while j < t.len() && token_cs(t[j]) {
                    j += 1;
                }
                if j - s < 10 {
                    ok = false;
                    break;
                }
                parts += 1;
                if parts == 3 || j >= t.len() || t[j] != b'.' {
                    break;
                }
                j += 1;
            }
            if ok && parts == 3 {
                // (GitHub gives every download a token of its own, for that file and some minutes)
                if !open_download(&text[..i]) {
                    raw.push((i, j, "jwt", "JSON Web Token"));
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    // private key blocks
    let mut from = 0;
    while let Some(k) = text[from..].find("-----BEGIN ") {
        let s = from + k;
        let head_end = text[s..].find('\n').map(|x| s + x).unwrap_or(text.len());
        let head = &text[s..head_end];
        if head.contains("PRIVATE KEY") {
            let end = text[s..].find("-----END ").and_then(|e| text[s + e..].find('\n').map(|n| s + e + n).or(Some(text.len()))).unwrap_or(head_end);
            raw.push((s, end, "private-key", "private key block"));
            from = end.max(s + 1);
        } else {
            from = s + 11;
        }
    }
    // .env-style lines
    let mut off = 0;
    for line in text.split('\n') {
        if let Some((a, b)) = env_line(line.trim_end_matches('\r')) {
            raw.push((off + a, off + b, "env-secret", "password or key in a setting"));
        }
        for (a, b) in json_keys(line) {
            raw.push((off + a, off + b, "env-secret", "password or key in a setting"));
        }
        for (a, b) in signs_in(line) {
            raw.push((off + a, off + b, "sign-in", "password or pass for a sign-in"));
        }
        off += line.len() + 1;
    }
    // sk- inside sk-ant- is one hit; keep the longest of overlapping hits
    raw.sort_by(|a, b| a.0.cmp(&b.0).then((b.1 - b.0).cmp(&(a.1 - a.0))));
    let mut hits: Vec<(usize, usize, &'static str, &'static str)> = vec![];
    for h in raw {
        if hits.last().map(|l| h.0 < l.1).unwrap_or(false) {
            continue;
        }
        hits.push(h);
    }
    // high-entropy strings outside the hits above
    let cs = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'_' | b'-' | b'=');
    let mut i = 0;
    let mut extra = vec![];
    while i < t.len() {
        if !cs(t[i]) || (i > 0 && cs(t[i - 1])) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < t.len() && cs(t[j]) {
            j += 1;
        }
        let tok = &text[i..j];
        let n = tok.len();
        if (24..=200).contains(&n) && !hits.iter().any(|h| i < h.1 && j > h.0) {
            let (up, lo, dg) = (tok.bytes().any(|b| b.is_ascii_uppercase()), tok.bytes().any(|b| b.is_ascii_lowercase()), tok.bytes().any(|b| b.is_ascii_digit()));
            let hex = tok.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
            let slashes = tok.matches('/').count();
            let pathish = slashes >= 2 || tok.starts_with('/') || tok.contains("//");
            let e = entropy(tok.trim_end_matches('='));
            let need = entropy_min.min(0.85 * (n as f64).log2());
            if dg && (up as u8 + lo as u8) >= 1 && (up && lo) && !hex && !pathish && e >= need && !harmless(&text[..i], tok) {
                extra.push((i, j, "high-entropy", "random-looking text"));
            }
        }
        i = j;
    }
    hits.extend(extra);
    hits.sort_by_key(|h| h.0);
    // (the lines are counted once, from hit to hit)
    let (mut line, mut at) = (1, 0);
    hits.into_iter()
        .map(|(s, e, rule, label)| {
            line += text[at..s].matches('\n').count();
            at = s;
            Hit { rule, label, start: s, end: e, line, text: text[s..e].to_string() }
        })
        .collect()
}

/// source code: a word without quotes is a name or a sum there, never a key itself
const CODE: [&str; 44] = [
    "c", "h", "cc", "cpp", "cxx", "hh", "hpp", "hxx", "inl", "m", "mm", "rs", "go", "js", "mjs", "cjs", "jsx", "ts", "tsx", "java", "kt", "swift", "cs", "gd", "gdshader", "glsl", "hlsl", "wgsl", "lua", "py", "rb", "php", "dart", "scala", "zig", "nim", "odin",
    "jai", "asm", "s", "vala", "ex", "hs", "ml",
];
fn is_code(path: &str) -> bool {
    basename(path).rsplit_once('.').is_some_and(|(_, e)| CODE.contains(&e.to_ascii_lowercase().as_str()))
}
/// `scan_text` for what stands in a file. In code `key = SOME_NAME;` and `"key": "ui_accept_button"` are no secrets, so of the
/// lines that look like those of a .env file only these count: a text in quotes that is not made of words, any text in quotes
/// under the name of a password or a secret, and whatever looks like a random key by itself
pub fn scan_file(path: &str, text: &str, entropy_min: f64) -> Vec<Hit> {
    let mut hits = scan_text(text, entropy_min);
    if is_code(path) {
        hits.retain(|h| {
            let quoted = h.start > 0 && matches!(text.as_bytes()[h.start - 1], b'"' | b'\'');
            let name = after(near(&text[..h.start]), |c| c == '\n').to_uppercase();
            h.rule != "env-secret"
                || quoted && (worded(&h.text) < 0.7 || ["PASS", "PWD", "SECRET", "CREDENTIAL"].iter().any(|w| name.contains(w)))
                || !scan_text(&h.text, entropy_min).is_empty()
        });
    }
    hits
}

/// a file whose name says it holds secrets (.env, keys, certificates with private parts, credential stores)
pub fn secret_name(path: &str) -> Option<&'static str> {
    let name = basename(path).to_lowercase();
    // (Windows opens `.env::$DATA` as `.env`)
    let name = if cfg!(windows) { name.split(':').next().unwrap_or("").trim_end_matches(['.', ' ']).to_string() } else { name };
    if name.ends_with(".pub") {
        return None;
    }
    if name == ".env" || (name.starts_with(".env.") && ![".env.example", ".env.sample", ".env.template", ".env.dist", ".env.defaults"].contains(&name.as_str())) {
        return Some(".env file");
    }
    for ext in [".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk"] {
        if name.ends_with(ext) {
            return Some("key or certificate store");
        }
    }
    if ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].iter().any(|k| name == *k || name.starts_with(&format!("{}_", k)) || name.starts_with(&format!("{}.", k))) {
        return Some("SSH private key");
    }
    if ["credentials", "credentials.json", ".credentials.json", "credentials.toml", ".claude.json", ".git-credentials", ".netrc", "_netrc", ".pgpass", ".npmrc", ".pypirc", "auth.json", "server-key.txt", "creds.env", "keys.dat"].contains(&name.as_str()) || name.starts_with("research-keys.json") {
        return Some("credentials file");
    }
    if name.contains("firebase-adminsdk") {
        return Some("private key of a Google project");
    }
    // (a secretary is no secret, and an example shows what is to be filled in)
    if [".example", ".sample", ".template"].iter().any(|e| name.contains(e)) {
        return None;
    }
    if name.match_indices("secret").any(|(i, w)| !["ar", "ion", "ive"].iter().any(|e| name[i + w.len()..].starts_with(e))) || name.contains("api-key") || name.contains("api_key") || name.contains("apikey") {
        return Some("file named like a secret");
    }
    None
}

/// a place in a project that holds secrets or belongs to git or a CLI (approve.ts keeps the same list for the models' own
/// file tools, extensions\shared.mjs this whole one for grep and find); `rel` is the path inside the project
pub fn secret_place(rel: &Path) -> bool {
    let segs: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    let Some((name, dirs)) = segs.split_last() else { return true };
    // (`.git::$INDEX_ALLOCATION` is `.git` to Windows, `.env::$DATA` is `.env`: no plain name has a colon there)
    if cfg!(windows) && rel.components().any(|c| matches!(c, std::path::Component::Normal(s) if s.to_string_lossy().contains(':'))) {
        return true;
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    dirs.iter().any(|d| [".git", ".agents", ".ssh", ".aws", ".gnupg", ".gemini", ".claude", ".codex", ".devin", "secret", "secrets", "keys"].contains(&d.as_str()))
        || dirs.windows(2).any(|w| w[0] == ".config" && ["gh", "devin"].contains(&w[1].as_str()))
        || secret_name(name).is_some()
        || (["token", "password", "credential"].iter().any(|w| name.contains(w)) && ["txt", "json", "xml", "env", "ini"].contains(&ext))
}

/// project instruction files a cloud CLI may load on its own: CLAUDE.md and the Claude settings files, AGENTS.md /
/// GEMINI.md / .agents rules and skills (the Antigravity CLI walks up from its folder to the repository root). Looked for
/// in `folder` and its parents up to the git top (never above it, never in a user's home configuration).
pub fn instruction_files(folder: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![folder.to_path_buf()];
    if !folder.join(".git").exists() {
        let mut p = folder.parent();
        for _ in 0..12 {
            let Some(d) = p else { break };
            dirs.push(d.to_path_buf());
            if d.join(".git").exists() {
                break;
            }
            p = d.parent();
        }
        // not inside a repository: only the folder itself
        if !dirs.last().map(|d| d.join(".git").exists()).unwrap_or(false) {
            dirs.truncate(1);
        }
    }
    let home = crate::os::home();
    let mut out = vec![];
    for d in dirs {
        if home.as_ref().map(|h| same_path(h, &d)).unwrap_or(false) {
            continue;
        }
        for f in ["CLAUDE.md", "CLAUDE.local.md", r".claude\CLAUDE.md", r".claude\settings.json", r".claude\settings.local.json", "AGENTS.md", "AGENTS.override.md", "GEMINI.md", r".agents\rules.json", r".agents\skills.json", r".gemini\GEMINI.md"] {
            let p = d.join(crate::os::rel(f));
            if p.is_file() {
                out.push(p);
            }
        }
        for sub in [r".agents\rules", r".claude\rules"] {
            if let Ok(rd) = std::fs::read_dir(d.join(crate::os::rel(sub))) {
                for e in rd.flatten().take(50) {
                    if e.path().extension().map(|x| x == "md").unwrap_or(false) {
                        out.push(e.path());
                    }
                }
            }
        }
        if let Ok(rd) = std::fs::read_dir(d.join(".agents").join("skills")) {
            for e in rd.flatten().take(50) {
                let s = e.path().join("SKILL.md");
                if s.is_file() {
                    out.push(s);
                }
            }
        }
    }
    out
}

/// can the provider's CLI be told not to load the folder's instruction files? (Claude: yes, CLAUDE_CODE_DISABLE_CLAUDE_MDS=1
/// and --setting-sources user; Codex: yes, its size limit for them set to 0; Devin: yes, its settings say whose files it reads; the Antigravity CLI has no such flag in 1.x)
pub fn can_disable_instructions(provider: &str) -> Option<&'static str> {
    match provider {
        "claude" => Some("CLAUDE_CODE_DISABLE_CLAUDE_MDS=1 and --setting-sources user"),
        "codex" => Some("project_doc_max_bytes=0"),
        "devin" => Some("read_config_from: nothing"),
        _ => None,
    }
}

/// one file a send carries: path, hash, size, and its text when it is text (kept for the owner)
pub struct FileSeen {
    pub path: String,
    pub sha: String,
    pub bytes: u64,
    pub text: Option<String>,
    pub name_rule: Option<&'static str>,
}
pub fn read_file_seen(p: &Path) -> Option<FileSeen> {
    let md = std::fs::metadata(p).ok()?;
    if !md.is_file() {
        return None;
    }
    let bytes = md.len();
    let data = if bytes <= FILE_MAX { std::fs::read(p).ok()? } else { vec![] };
    let sha = if data.is_empty() && bytes > 0 { format!("(over {} MB, not hashed)", FILE_MAX / 1048576) } else { sha256_hex(&data) };
    let text = if data.is_empty() || data.iter().take(8192).any(|&b| b == 0) { None } else { Some(String::from_utf8_lossy(&data).into_owned()) };
    Some(FileSeen { path: p.to_string_lossy().into_owned(), sha, bytes, text, name_rule: secret_name(&p.to_string_lossy()) })
}

/// the kind of a secrets card that asks about files in the folder, and not about words on their way out
pub const FOLDER: &str = "folder";
/// ... and what it asks: "shim.c may hold a secret. May Claude read it?"
pub fn folder_words(hits: &[Value], who: &str) -> String {
    let mut names: Vec<String> = vec![];
    for h in hits {
        let n = basename(str_of(h, "where"));
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let one = names.len() == 1;
    let more = if names.len() > 3 { format!(" and {} more", names.len() - 3) } else { String::new() };
    format!("{}{} may hold a secret. May {} read {}?", names.iter().take(3).cloned().collect::<Vec<_>>().join(", "), more, who, if one { "it" } else { "them" })
}

/// files in a folder the scan flags (by name or content), relative path -> hits; .git, node_modules, target, .agents skipped. false: there is more in it
/// than is looked through here
pub fn scan_folder(root: &Path, entropy_min: f64) -> (Vec<(String, FileSeen, Vec<Hit>)>, bool) {
    let (mut out, mut all) = (vec![], true);
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut n = 0;
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if ![".git", "node_modules", "target", ".agents", ".venv", "__pycache__", "dist", "build"].contains(&name.as_str()) {
                    if depth < 10 { stack.push((p, depth + 1)) } else { all = false }
                }
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            n += 1;
            if n > SCAN_FILES_MAX {
                (stack, all) = (vec![], false);
                break;
            }
            let Some(fs) = read_file_seen(&p) else { continue };
            all &= fs.bytes <= FILE_MAX || !reads_as_text(&p);
            let hits = fs.text.as_deref().map(|t| scan_file(&name, t, entropy_min)).unwrap_or_default();
            if fs.name_rule.is_some() || !hits.is_empty() {
                let rel = p.strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| fs.path.clone());
                out.push((rel, fs, hits));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    (out, all)
}
fn reads_as_text(p: &Path) -> bool {
    let mut b = vec![];
    std::fs::File::open(p).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 8192), &mut b)).is_ok() && !b.contains(&0)
}

pub fn egress_file(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.egress.jsonl", pid))
}
pub fn blob_dir(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.egress-files", pid))
}

pub(crate) fn hit_json(h: &Hit, wher: &str) -> Value {
    json!({"rule": h.rule, "label": h.label, "masked": if h.rule == "private-key" { format!("-----BEGIN ... PRIVATE KEY----- ({} characters)", h.text.len()) } else { mask(&h.text) },
        "where": wher, "line": h.line, "fp": fingerprint(h.rule, &h.text)})
}
fn name_hit_json(rel: &str, why: &str) -> Value {
    json!({"rule": "secret-file-name", "label": why, "masked": basename(rel), "where": rel, "line": 0, "fp": fingerprint("secret-file-name", &rel.to_lowercase())})
}

/// what one send carries, after the scan
struct Checked {
    files: Vec<Value>,
    hits: Vec<Value>,
}

/// is this a card of Vabrik's own, answered to a thread here (own_card) and not to a model's program?
/// the chat something belongs to: its roles and helpers work for the chat that sent them out
pub(crate) fn chat_of(kind: &LiveKind, id: Option<&str>) -> Option<String> {
    match kind {
        LiveKind::Sub { parent, .. } | LiveKind::Disp { parent, .. } => Some(parent.clone()),
        _ => id.map(String::from),
    }
    .filter(|s| !s.is_empty())
}
/// what the chat is told about things that a maker's program sent by itself. A known kind of key is said once each. A long random
/// word is mostly a checksum: one quiet line in a chat, and the list keeps the rest
fn went_words(news: &[Value], maker: &str, listed: bool) -> Option<(&'static str, String)> {
    let known: Vec<String> = news.iter().filter(|h| h["rule"] != json!("high-entropy")).map(|h| format!("{} ({})", str_of(h, "label"), str_of(h, "masked"))).collect();
    let where_ = if listed { " It is listed under Records, Sent to the cloud." } else { "" };
    if !known.is_empty() {
        return Some(("error", format!("{} has read what looks like a secret: {}. A step of its own showed it, so it has gone out already. If it is real, change it.{}", maker, known.join(", "), where_)));
    }
    (!news.is_empty()).then(|| ("info", format!("{} has read a long random word, most likely a checksum. Vabrik will not mention more of these in this chat.{}", maker, if listed { " They are listed under Records, Sent to the cloud." } else { "" })))
}

pub(crate) fn waits_here(req: &str) -> bool {
    req.starts_with("sec-") || req.starts_with("own-")
}

impl Shared {
    // ---------------------------------------------------------------- settings per project
    pub fn provider_off(&self, pid: &str, provider: &str) -> bool {
        self.lock().projects.recs.get(pid).map(|r| r["egressOff"][provider] == json!(true)).unwrap_or(false)
    }
    pub(crate) fn fps_of(&self, pid: &str) -> HashSet<String> {
        self.lock().projects.recs.get(pid).and_then(|r| r["egressFp"].as_array().map(|a| a.iter().map(|x| str_of(x, "fp").to_string()).collect())).unwrap_or_default()
    }
    /// what the owner let go to this receiver in this chat (with its roles and helpers): the receiver has it, so the same words
    /// are not asked about again there. Only fingerprints, and only until Vabrik is closed
    pub(crate) fn let_go(&self, lid: u64, pid: &str, prov: &str) -> HashSet<String> {
        let Some(k) = self.went_to(lid, pid, prov) else { return HashSet::new() };
        self.sec_gone.lock().unwrap_or_else(|e| e.into_inner()).get(&k).cloned().unwrap_or_default()
    }
    /// ... one name may stand for several receivers: a paid service is told by its model, another PC by its number
    fn went_to(&self, lid: u64, pid: &str, prov: &str) -> Option<String> {
        let c = self.lock();
        let l = c.lives.get(&lid)?;
        let to = match (&l.remote, &l.card_id) {
            (Some(pc), _) => format!("pc {}", pc),
            _ if crate::projects::is_cli_provider(prov) => prov.to_string(),
            (None, card) => format!("{} {}", prov, card.as_ref()?),
        };
        chat_of(&l.kind, l.id.as_deref()).map(|s| format!("{}|{}|{}", pid, s, to))
    }
    pub(crate) fn entropy_of(&self, pid: &str) -> f64 {
        self.lock().projects.recs.get(pid).and_then(|r| r["egressEntropy"].as_f64()).filter(|x| (3.0..=6.0).contains(x)).unwrap_or(ENTROPY_DEFAULT)
    }

    /// the owner's per-provider switch: off cuts the provider at once (its running turns stop, its sub-agents end
    /// "stopped", nothing more is sent); on lets new turns start again
    pub fn project_provider_switch(self: &Arc<Self>, pid: &str, provider: &str, off: bool) -> Result<Value, String> {
        if !PROVIDERS.contains(&provider) {
            return Err(format!("Unknown cloud provider \"{}\".", provider));
        }
        self.with_proj(pid, |r| {
            if !r["egressOff"].is_object() {
                r["egressOff"] = json!({});
            }
            r["egressOff"][provider] = json!(off);
            // (its runs in the cloud too: switching the company on again does not bring that back, it has a warning of its own)
            crate::cloud::fitting(r);
            if !r["egressLog"].is_array() {
                r["egressLog"] = json!([]);
            }
            r["egressLog"].as_array_mut().unwrap().push(json!({"at": now_ms(), "by": "owner", "what": format!("{} switched {}", crate::projects::provider_name(provider), if off { "OFF" } else { "on" })}));
            Ok(())
        })?;
        let mut stopped = vec![];
        if off {
            // every child of this project on that provider: its turn is aborted (the adapter kills the CLI), and a
            // sub-agent is marked cancelled so its runner ends it as "stopped"
            let lids: Vec<(u64, Option<String>)> = {
                let mut c = self.lock();
                let v: Vec<(u64, Option<String>)> = c
                    .lives
                    .values()
                    .filter(|l| l.card_id.as_deref().map(|cid| cid.starts_with(&format!("{}:", provider))).unwrap_or(false))
                    .filter_map(|l| match &l.kind {
                        LiveKind::Orch { pid: p } | LiveKind::Disp { pid: p, .. } if p == pid => Some((l.lid, None)),
                        LiveKind::Sub { pid: p, sub, .. } if p == pid => Some((l.lid, Some(sub.clone()))),
                        _ => None,
                    })
                    .collect();
                for (_, s) in &v {
                    if let Some(s) = s {
                        c.projects.cancel.insert(s.clone());
                    }
                }
                v
            };
            for (lid, sub) in lids {
                self.sec_cancel_all(lid);
                self.abort_live(lid);
                stopped.push(json!({"lid": lid, "sub": sub}));
            }
            self.emit(json!({"t": "notice", "level": "warn", "text": format!("{} is switched off for this project: {} running turn(s) stopped; nothing more is sent.", crate::projects::provider_name(provider), stopped.len())}));
        }
        self.emit_projects();
        Ok(json!({"ok": true, "off": off, "stopped": stopped}))
    }

    /// the owner's false-positive mark for one hit (from a card or the Egress tab)
    pub fn project_egress_fp(self: &Arc<Self>, pid: &str, hits: &[Value]) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            if !r["egressFp"].is_array() {
                r["egressFp"] = json!([]);
            }
            let a = r["egressFp"].as_array_mut().unwrap();
            for h in hits {
                let fp = str_of(h, "fp");
                if fp.is_empty() || a.iter().any(|x| x["fp"] == json!(fp)) {
                    continue;
                }
                a.push(json!({"fp": fp, "rule": h["rule"], "masked": h["masked"], "where": h["where"], "at": now_ms(), "by": "owner"}));
            }
            Ok(())
        })?;
        self.emit_projects();
        Ok(json!({"ok": true}))
    }
    pub fn project_egress_fp_remove(self: &Arc<Self>, pid: &str, fp: &str) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            if let Some(a) = r["egressFp"].as_array_mut() {
                a.retain(|x| x["fp"] != json!(fp));
            }
            Ok(())
        })?;
        self.emit_projects();
        Ok(json!({"ok": true}))
    }
    /// "allow once" for a file the scan withheld from Claude: readable in the next Claude turn of this project only
    pub fn project_egress_allow_file(self: &Arc<Self>, pid: &str, path: &str, sha: &str) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            if !r["egressAllowNext"].is_array() {
                r["egressAllowNext"] = json!([]);
            }
            r["egressAllowNext"].as_array_mut().unwrap().push(json!({"path": path, "sha": sha, "at": now_ms()}));
            Ok(())
        })?;
        self.emit_projects();
        Ok(json!({"ok": true}))
    }
    /// the Egress tab's extra facts: the instruction files a cloud CLI may load from the project folder, and whether it does
    pub fn project_egress_info(&self, pid: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let allowed = crate::policies::file_value(&self.cfg, pid, "cliInstructions") == json!(true);
        let files: Vec<Value> = instruction_files(&folder)
            .iter()
            .filter_map(|p| read_file_seen(p))
            .map(|f| json!({"path": f.path, "sha": f.sha, "bytes": f.bytes}))
            .collect();
        let off = |p: &str| if allowed { "may load them (policy on)".to_string() } else { format!("not loaded: Vabrik passes {}", can_disable_instructions(p).unwrap_or("")) };
        let gemini = if allowed { "may load them (policy on)" } else { "may still load them: the Antigravity CLI has no switch to stop it (Vabrik logs and scans them)" };
        Ok(json!({"files": files, "allowed": allowed, "claude": off("claude"), "gemini": gemini, "codex": off("codex"), "devin": off("devin"), "entropy": rec["egressEntropy"].as_f64().unwrap_or(ENTROPY_DEFAULT)}))
    }

    /// the text of a file a send carried (as it was when it left)
    pub fn project_egress_file(&self, pid: &str, sha: &str) -> Result<Value, String> {
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("That file is not in the list of what was sent.".into());
        }
        let t = std::fs::read_to_string(blob_dir(&self.cfg, pid).join(sha)).map_err(|_| "The file's text was not kept (binary or over 2 MB).".to_string())?;
        Ok(json!({"sha": sha, "text": t}))
    }
    /// the text of one egress entry (the owner reads what went out)
    pub fn project_egress_text(&self, pid: &str, n: u64) -> Result<Value, String> {
        let s = std::fs::read_to_string(egress_file(&self.cfg, pid)).map_err(|_| "Vabrik kept no text of what this project sent.".to_string())?;
        for ln in s.lines().rev() {
            let Ok(v) = serde_json::from_str::<Value>(ln) else { continue };
            if v["n"].as_u64() == Some(n) {
                return Ok(v);
            }
        }
        Err("That entry is not in the list of what was sent.".into())
    }

    fn keep_blob(&self, pid: &str, f: &FileSeen) {
        if let Some(t) = &f.text {
            if f.sha.len() == 64 {
                let d = blob_dir(&self.cfg, pid);
                let _ = std::fs::create_dir_all(&d);
                let p = d.join(&f.sha);
                if !p.exists() {
                    let _ = std::fs::write(p, t);
                }
            }
        }
    }

    /// who a child is (project, role, sub-agent, provider, model, cwd) for the egress log
    pub(crate) fn egress_who(&self, lid: u64) -> Option<(String, String, Option<String>, Option<String>, String, String, String)> {
        let c = self.lock();
        let l = c.lives.get(&lid)?;
        let (pid, role, sub) = match &l.kind {
            LiveKind::Orch { pid } => (pid.clone(), "architect".to_string(), None),
            LiveKind::Disp { pid, sub, .. } => (pid.clone(), "dispatcher".to_string(), Some(sub.clone())),
            LiveKind::Sub { pid, sub, .. } => {
                let role = c.projects.recs.get(pid).and_then(|r| r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).map(|s| str_of(s, "role").to_string()))).unwrap_or_else(|| "sub-agent".into());
                (pid.clone(), role, Some(sub.clone()))
            }
            // (chats without a project: one record for all of them, chats.rs)
            LiveKind::Plain => (crate::chats::PLAIN.to_string(), "chat".to_string(), None),
            LiveKind::Research => return None,
        };
        let card = l.card_id.clone().unwrap_or_default();
        let (prov, model) = card.split_once(':').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or(("local".into(), card.clone()));
        Some((pid, role, sub, l.id.clone(), prov, model, l.cwd.clone()))
    }

    /// what a tool of the toolbox gives a company's model (toolbox/way.rs): its words, and the words in its pictures, by the same
    /// check as every Vabrik tool result; each picture as an entry of its own with its size. No copy of a picture is kept here
    pub(crate) fn toolbox_leaves(self: &Arc<Self>, lid: u64, tool: &str, res: &mut Value) {
        let company = |c: &crate::core::Core| c.lives.get(&lid).and_then(|l| l.card_id.as_deref()).and_then(|k| k.split_once(':')).is_some_and(|x| crate::projects::is_cloud_provider(x.0));
        if !company(&self.lock()) {
            return;
        }
        let Some((pid, role, sub, sid, prov, model, _)) = self.egress_who(lid) else {
            // (nobody to check it for: then it does not go)
            *res = json!({"text": "Vabrik could not check this answer, so it was not sent.", "isError": true});
            return;
        };
        let pictures = res["pictures"].as_array().cloned().unwrap_or_default();
        // (all that goes to a paid service is looked at on its way out, the pictures too: service.rs)
        if prov == crate::service::PROVIDER {
            return;
        }
        let (mut seen, mut unread) = (String::new(), false);
        for p in &pictures {
            match crate::prints::unbase64(str_of(p, "data")).ok_or(String::new()).and_then(|b| crate::toolbox::look::words_in(&b, &self.cfg)) {
                Ok(t) => seen.push_str(&(t + "\n")),
                Err(_) => unread = true,
            }
        }
        let text = str_of(res, "text").to_string();
        let all = if seen.trim().is_empty() { text.clone() } else { format!("{}\n[the words in its picture] {}", text, seen) };
        // (a model that does not see gets the words of a picture or of a scanned page in the text itself)
        let r = self.egress_tool_shown(lid, json!({"text": all}), &all);
        if r["isError"] == json!(true) {
            *res = r;
            return;
        }
        if unread {
            res["pictures"] = json!([]);
            res["text"] = json!(format!("{}\n(Vabrik could not check the words in the picture, so the picture was not sent.)", text));
            return;
        }
        for p in &pictures {
            let bytes = str_of(p, "data").len() as u64 * 3 / 4;
            self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, &prov, &model, "picture", "", bytes, vec![], vec![], "sent", &format!("a picture from the tool {} (no copy is kept here)", tool));
        }
    }

    /// a local model's question that goes to the owner's subscription as a source of the Research page (lookup.rs)
    pub(crate) fn egress_question(&self, lid: u64, prov: &str, model: &str, q: &str) {
        if let Some((pid, role, sub, sid, ..)) = self.egress_who(lid) {
            self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, prov, model, "web question", q, q.len() as u64, vec![], vec![], "sent", &format!("a question to the web, with {} as a source on the Research page", crate::projects::provider_name(prov)));
        }
    }

    /// one entry in the project's egress log (and its exact text in the egress file)
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn egress_log(&self, pid: &str, sid: Option<&str>, sub: Option<&str>, role: &str, prov: &str, model: &str, kind: &str, text: &str, bytes: u64, files: Vec<Value>, hits: Vec<Value>, decision: &str, note: &str) -> u64 {
        // (with several accounts of one maker: whose it went to, accounts.rs)
        let acc = self.account_sent(pid, sid, sub, prov, role);
        let label = format!("{}{}", crate::projects::cloud_label(prov, model), acc.as_str().map(|a| format!(", {}", a)).unwrap_or_default());
        let t: String = text.chars().take(TEXT_KEEP).collect();
        let at = now_ms();
        let file = egress_file(&self.cfg, pid);
        let blocked = matches!(decision, "blocked" | "provider-off");
        let (files_n, hits_n) = (files.len(), hits.len());
        let n = self
            .with_proj(pid, |r| {
                let n = r["egressN"].as_u64().unwrap_or(0) + 1;
                r["egressN"] = json!(n);
                if !r["egress"].is_array() {
                    r["egress"] = json!([]);
                }
                let a = r["egress"].as_array_mut().unwrap();
                a.push(json!({"n": n, "at": at, "sid": sid, "sub": sub, "role": role, "model": {"provider": prov, "id": model}, "provider": prov,
                    "modelLabel": label, "account": acc, "kind": kind, "bytes": bytes, "files": files, "hits": hits, "decision": decision, "blocked": blocked, "note": note}));
                let k = a.len();
                if k > KEEP_ENTRIES {
                    a.drain(..k - KEEP_ENTRIES);
                }
                let line = json!({"n": n, "at": at, "kind": kind, "text": t});
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
                    let _ = writeln!(f, "{}", line);
                }
                Ok(n)
            })
            .unwrap_or(0);
        if pid == crate::chats::PLAIN {
            return n;
        }
        // the run timeline: a send (or a stopped one) on the role's lane, pointing at this egress entry
        let run = match sub {
            Some(s) => self.lock().projects.recs.get(pid).and_then(|r| r["subs"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(s)).map(|x| str_of(x, "parent").to_string()))).unwrap_or_default(),
            None => sid.unwrap_or("").to_string(),
        };
        // (a push by the owner belongs to no session and no sub-agent: it has the lane "owner")
        let stub = json!({"a": sub.or(sid).unwrap_or(role), "r": role, "m": format!("{}/{}", prov, model), "ml": label, "p": prov, "run": run, "sub": sub});
        let size = if bytes >= 1024 { format!("{:.1} KB", bytes as f64 / 1024.0) } else { format!("{} B", bytes) };
        self.tl(pid, crate::timeline::mark(&stub, "send", &format!("{} {}", kind, size), json!({"kind": kind, "bytes": bytes, "decision": decision, "blocked": blocked, "egress": n, "provider": prov, "files": files_n, "hits": hits_n, "note": note})));
        n
    }

    /// files a send carries: read, hashed, kept, scanned (names and text), minus the owner's false positives
    fn check_files(&self, pid: &str, paths: &[String], fps: &HashSet<String>, ent: f64, out: &mut Checked) {
        let home = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
        for p in paths {
            // a model's path to another computer: only looking at the file would call that computer. What the model read is in
            // the send's own text and was scanned there
            if off_pc(Path::new(p)) && !inside(Path::new(p), &home) {
                out.files.push(json!({"path": p, "sha": null, "bytes": null, "note": "on another computer or a device; Vabrik did not open it"}));
                continue;
            }
            let Some(f) = read_file_seen(Path::new(p)) else {
                out.files.push(json!({"path": p, "sha": null, "bytes": null, "note": "not a readable file"}));
                continue;
            };
            self.keep_blob(pid, &f);
            if let Some(why) = f.name_rule {
                let h = name_hit_json(&f.path, why);
                if !fps.contains(str_of(&h, "fp")) {
                    out.hits.push(h);
                }
            }
            if let Some(t) = &f.text {
                let mut found = scan_file(&f.path, t, ent);
                // (the words of a picture, a scanned page or a film that the owner sent along)
                if crate::attach::from_picture(&self.cfg, Path::new(p)) {
                    let more: Vec<Hit> = scan_picture(t).into_iter().filter(|h| !found.iter().any(|f| f.rule == h.rule)).collect();
                    found.extend(more);
                }
                for h in found {
                    let j = hit_json(&h, &f.path);
                    if !fps.contains(str_of(&j, "fp")) {
                        out.hits.push(j);
                    }
                }
            }
            out.files.push(json!({"path": f.path, "sha": f.sha, "bytes": f.bytes, "secretName": f.name_rule}));
        }
    }

    /// does the look for secrets find something here that the owner has not called harmless?
    pub(crate) fn finds(&self, pid: &str, text: &str) -> bool {
        let fps = self.fps_of(pid);
        scan_text(text, self.entropy_of(pid)).iter().any(|h| !fps.contains(str_of(&hit_json(h, ""), "fp")))
    }
    /// the card for a send the scan stopped: Keep blocked / Allow in this chat / False positive (this project). Blocks until the
    /// owner answers, the child goes, or Vabrik closes ("gone" or "block" for the last two: neither lets it go). A chat with Auto+ gets no card ("auto+"): it goes,
    /// and the chat says so once for each key
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn secrets_card(self: &Arc<Self>, lid: u64, pid: &str, prov: &str, label: &str, role: &str, kind: &str, hits: &[Value], files: &[Value], bytes: u64, cwd: &str) -> String {
        let req = format!("sec-{}", rand_hex(6));
        let who = crate::service::maker(&self.cfg, prov, label);
        let there = {
            let c = self.lock();
            c.lives.get(&lid).filter(|l| self.plus_now(&c, l)).map(|l| (chat_of(&l.kind, l.id.as_deref()).unwrap_or_default(), l.id.clone()))
        };
        if let Some((chat, sid)) = there {
            let news: Vec<String> = {
                let mut t = self.sec_told.lock().unwrap_or_else(|e| e.into_inner());
                let t = t.entry(chat).or_default();
                hits.iter().filter(|h| h["rule"] != json!("high-entropy") && t.insert(format!("{} {}", who, str_of(h, "fp")))).map(|h| format!("{} ({})", str_of(h, "label"), str_of(h, "masked"))).collect()
            };
            if !news.is_empty() {
                let listed = if pid != crate::chats::PLAIN { " It is listed under Records, Sent to the cloud." } else { "" };
                self.emit(json!({"t": "notice", "sid": sid, "level": "warn", "text": format!("Auto+ let through to {} what looks like a secret: {}. If it is real, change it.{}", who, news.join(", "), listed)}));
            }
            return "auto+".into();
        }
        let key = self.went_to(lid, pid, prov);
        let never = if key.is_some() { "This check asks you each time, except on Auto+. A yes counts for the same words in this chat, until Vabrik is closed." } else { "This check asks you each time, except on Auto+." };
        let p = json!({"id": req, "tool": "secrets", "input": {"provider": who, "model": label, "role": role, "kind": kind, "hits": hits, "files": files, "bytes": bytes, "project": pid, "holds": key.is_some()},
            "cwd": cwd, "warn": [], "never": never});
        let warn = if kind == FOLDER { folder_words(hits, &who) } else { format!("Vabrik's secrets scan stopped a send to {} ({} hit{}): you decide on the card.", who, hits.len(), if hits.len() == 1 { "" } else { "s" }) };
        let decision = self.own_card(lid, &p, Some(warn));
        if decision == "fp" {
            let _ = self.project_egress_fp(pid, hits);
        }
        if let Some(key) = key.filter(|_| decision == "allow") {
            self.sec_gone.lock().unwrap_or_else(|e| e.into_inner()).entry(key).or_default().extend(hits.iter().map(|h| str_of(h, "fp").to_string()));
        }
        decision
    }
    /// files of the working folder with something like a key inside: may this maker's model read them? One card for all that are
    /// new, and the answer stays: "not a secret" for the project, "allow" for the chat until Vabrik is closed, "keep" for the
    /// project (in a chat without one: until Vabrik is closed). Gives the fingerprints that hold nothing back
    #[allow(clippy::too_many_arguments)]
    fn folder_ask(self: &Arc<Self>, lid: u64, pid: &str, prov: &str, label: &str, role: &str, cwd: &str, found: &[(String, FileSeen, Vec<Hit>)]) -> HashSet<String> {
        let fine = || {
            let mut s = self.fps_of(pid);
            s.extend(self.let_go(lid, pid, prov));
            s
        };
        let here = format!("{}|{}", pid, self.went_to(lid, pid, prov).unwrap_or_default());
        let kept = || {
            let mut s = self.sec_kept.lock().unwrap_or_else(|e| e.into_inner()).get(&here).cloned().unwrap_or_default();
            if let Some(a) = self.lock().projects.recs.get(pid).and_then(|r| r["egressKept"].as_array().cloned()) {
                s.extend(a.iter().map(js_string));
            }
            s
        };
        let open = |ok: &HashSet<String>| {
            let kept = kept();
            let new = |h: &Value| !ok.contains(str_of(h, "fp")) && !kept.contains(str_of(h, "fp"));
            found.iter().filter(|(_, f, _)| f.name_rule.is_none())
                .map(|(rel, f, hits)| (f, hits.iter().map(|h| hit_json(h, rel)).filter(new).collect::<Vec<_>>()))
                .filter(|(_, hs)| !hs.is_empty()).collect::<Vec<_>>()
        };
        if open(&fine()).is_empty() {
            return fine();
        }
        // (several roles may start at once in the same folder: the first one asks, the others take its answer)
        let gate = self.sec_gate.lock().unwrap_or_else(|e| e.into_inner()).entry(pid.to_string()).or_default().clone();
        let _one = gate.lock().unwrap_or_else(|e| e.into_inner());
        let mut ok = fine();
        let ask = open(&ok);
        if ask.is_empty() {
            return ok;
        }
        let hits: Vec<Value> = ask.iter().flat_map(|(_, hs)| hs.iter().cloned()).collect();
        let files: Vec<Value> = ask.iter().map(|(f, _)| json!({"path": f.path, "sha": f.sha, "bytes": f.bytes})).collect();
        for (f, _) in &ask {
            self.keep_blob(pid, f);
        }
        let fps = || hits.iter().map(|h| str_of(h, "fp").to_string());
        match self.secrets_card(lid, pid, prov, label, role, FOLDER, &hits, &files, ask.iter().map(|(f, _)| f.bytes).sum(), cwd).as_str() {
            "allow" | "fp" | "auto+" => ok.extend(fps()),
            // (a chat that was stopped has not answered)
            "gone" => {}
            _ if pid == crate::chats::PLAIN => self.sec_kept.lock().unwrap_or_else(|e| e.into_inner()).entry(here.clone()).or_default().extend(fps()),
            _ => {
                let _ = self.with_proj(pid, |r| {
                    let mut a: Vec<Value> = r["egressKept"].as_array().cloned().unwrap_or_default();
                    a.extend(fps().map(|f| json!(f)));
                    r["egressKept"] = json!(a.split_off(a.len().saturating_sub(2000)));
                    Ok(())
                });
            }
        }
        ok
    }
    /// a card of Vabrik's own, which no model's program waits for: put up, and waited for on this thread. "allow", "fp" or
    /// "block"; a chat that ends or is stopped gives "gone", which lets nothing go either. `p["id"]` begins with sec- or own- (waits_here)
    pub(crate) fn own_card(self: &Arc<Self>, lid: u64, p: &Value, notice: Option<String>) -> String {
        let req = str_of(p, "id").to_string();
        let (tx, rx) = channel::<String>();
        self.sec_waits.lock().unwrap_or_else(|e| e.into_inner()).insert(req.clone(), tx);
        let tl_ag: Option<(String, Value)>;
        let sid = {
            let mut c = self.lock();
            tl_ag = c.lives.get(&lid).and_then(|l| crate::timeline::agent_of(&c, &l.kind, l.card_id.as_deref(), l.id.as_deref()));
            match c.lives.get_mut(&lid) {
                Some(l) => {
                    l.pending.push((req.clone(), p.clone()));
                    l.id.clone()
                }
                None => {
                    self.sec_waits.lock().unwrap_or_else(|e| e.into_inner()).remove(&req);
                    return "block".into();
                }
            }
        };
        if let Some((tp, st)) = &tl_ag {
            self.tl_card_open(tp, st, &req, p);
        }
        self.emit_sessions_now();
        self.emit(json!({"t": "approval", "sid": sid, "reqId": req, "toolId": req, "tool": p["tool"], "input": p["input"], "cwd": p["cwd"], "warn": [], "always": p["always"], "never": p["never"], "secrets": p["tool"] == json!("secrets")}));
        if let Some(t) = notice {
            self.emit(json!({"t": "notice", "sid": sid, "level": "warn", "text": t}));
        }
        self.push_sessions();
        // sec_answer says "answered" itself; every other end of the card is said here, so no device keeps showing it
        let mut said = false;
        let decision = loop {
            match rx.recv_timeout(Duration::from_millis(400)) {
                Ok(d) if d != STOPPED => {
                    said = true;
                    break d;
                }
                Ok(_) => break "block".into(),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break "block".into(),
                Err(_) => {
                    let gone = self.quitting.load(std::sync::atomic::Ordering::SeqCst) || {
                        let c = self.lock();
                        c.lives.get(&lid).map(|l| !l.pending.iter().any(|(r, _)| *r == req)).unwrap_or(true)
                    };
                    if gone {
                        break "block".into();
                    }
                }
            }
        };
        self.sec_waits.lock().unwrap_or_else(|e| e.into_inner()).remove(&req);
        {
            let mut c = self.lock();
            if let Some(l) = c.lives.get_mut(&lid) {
                l.pending.retain(|(r, _)| *r != req);
            }
        }
        self.push_sessions();
        self.tl_answer(&req, if decision == "block" { "deny" } else if decision.starts_with("said:") { "said" } else { decision.as_str() });
        if !said {
            self.emit(json!({"t": "approval_done", "sid": sid, "reqId": req, "allow": false, "decision": "block"}));
            return "gone".into();
        }
        decision
    }
    /// the owner answered a secrets card ("allow" | "block" | "fp"), which must be open in the session named. The window names
    /// none for a card that came before its child had an id; another device always names one (phone.rs).
    pub(crate) fn sec_answer(self: &Arc<Self>, sid: &str, req: &str, decision: &str, hint: Option<Value>) -> Result<Value, String> {
        let there = self.lock().lives.values().any(|l| (sid.is_empty() || l.id.as_deref() == Some(sid)) && l.pending.iter().any(|(r, _)| r == req));
        if !there {
            return Err("no such approval".into());
        }
        let tx = self.sec_waits.lock().unwrap_or_else(|e| e.into_inner()).remove(req).ok_or("no such approval")?;
        // before the waiting send goes on: it closes the card in the timeline
        if let Some(h) = hint {
            self.tl_hint(req, h);
        }
        // the answer first, then off the list: a card that is gone without an answer counts as blocked
        let _ = tx.send(decision.to_string());
        {
            let mut c = self.lock();
            if let Some(l) = c.live_by_sid(sid) {
                l.pending.retain(|(r, _)| r != req);
            }
        }
        self.push_sessions();
        // (what the owner answered to a question stands in the chat, with the call of the tool: question.rs)
        let decision = if decision.starts_with("said:") { "said" } else { decision };
        self.emit(json!({"t": "approval_done", "sid": sid, "reqId": req, "allow": decision != "block", "decision": decision}));
        Ok(json!({"ok": true, "decision": decision}))
    }
    /// a child being stopped: its open secrets cards end as "block"
    pub(crate) fn sec_cancel_all(&self, lid: u64) {
        let reqs: Vec<String> = self.lock().lives.get(&lid).map(|l| l.pending.iter().filter(|(r, _)| waits_here(r)).map(|(r, _)| r.clone()).collect()).unwrap_or_default();
        let mut w = self.sec_waits.lock().unwrap_or_else(|e| e.into_inner());
        for r in reqs {
            if let Some(tx) = w.remove(&r) {
                let _ = tx.send(STOPPED.into());
            }
        }
    }

    /// an adapter's H1SEND request: answered with {"allow", "reason", "denyReads", "n"} (on its own thread)
    pub(crate) fn egress_request(self: &Arc<Self>, lid: u64, req: &str, p: Value) {
        let d = self.egress_check(lid, &p);
        let mut c = self.lock();
        if let Some(l) = c.lives.get_mut(&lid) {
            l.odtool.retain(|r| r != req);
        }
        drop(c);
        self.odtool_answer(lid, req, &d);
    }

    /// the check before a send: provider switch, the secrets scan (text, files, instruction files the CLI may load on
    /// its own), the owner's card when something is found, and the log entry
    pub fn egress_check(self: &Arc<Self>, lid: u64, p: &Value) -> Value {
        let Some((pid, role, sub, sid, prov, model, cwd)) = self.egress_who(lid) else { return json!({"allow": true, "reason": "not a project role"}) };
        if !crate::projects::is_cloud_provider(&prov) {
            return json!({"allow": true});
        }
        self.boundary_look();
        let kind = match str_of(p, "kind") {
            "" => "prompt".to_string(),
            k => k.chars().take(40).collect(),
        };
        let text = str_of(p, "text").to_string();
        let mut bytes = text.len() as u64;
        let label = crate::projects::cloud_label(&prov, &model);
        if self.provider_off(&pid, &prov) {
            let n = self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, &prov, &model, &kind, &text, bytes, vec![], vec![], "provider-off", "the owner switched this provider off for the project");
            return json!({"allow": false, "n": n, "reason": format!("{} is stopped for this project (by the owner, on its Permissions page). Nothing was sent.", crate::projects::provider_name(&prov))});
        }
        // the owner may have closed the project to this maker since the chat or the role began
        let rec = self.lock().projects.recs.get(&pid).cloned();
        let closed = rec.as_ref().is_none_or(|r| r["boundary"]["mode"] != json!("cloud-ok") || !r["boundary"]["providers"].as_array().is_some_and(|a| a.iter().any(|x| x == &json!(prov))));
        // (a role works in a copy: where the project itself lies counts as well)
        let home = rec.filter(|_| pid != crate::chats::PLAIN).map(|r| PathBuf::from(str_of(&r, "folder"))).unwrap_or_else(|| PathBuf::from(&cwd));
        if closed || self.forced_local(Path::new(&cwd)) || self.forced_local(&home) {
            let n = self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, &prov, &model, &kind, &text, bytes, vec![], vec![], "blocked", "the project is not open to this maker");
            return json!({"allow": false, "n": n, "reason": format!("This stays on this PC now: {} may not get it. Nothing was sent.", crate::projects::provider_name(&prov))});
        }
        let harmless = self.fps_of(&pid);
        let mut fps = harmless.clone();
        fps.extend(self.let_go(lid, &pid, &prov));
        let ent = self.entropy_of(&pid);
        let mut ck = Checked { files: vec![], hits: vec![] };
        let paths: Vec<String> = p["files"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
        // (what a model read of a file of code is code too)
        let code = matches!(kind.as_str(), "tool-result" | "file-read") && !paths.is_empty() && paths.iter().all(|f| is_code(f));
        for h in if code { scan_file(&paths[0], &text, ent) } else { scan_text(&text, ent) } {
            let j = hit_json(&h, &kind);
            if !fps.contains(str_of(&j, "fp")) {
                ck.hits.push(j);
            }
        }
        // standing instructions (when they changed): part of this send
        if let Some(sys) = p["system"].as_str().filter(|s| !s.is_empty()) {
            bytes += sys.len() as u64;
            for h in scan_text(sys, ent) {
                let j = hit_json(&h, "standing instructions");
                if !fps.contains(str_of(&j, "fp")) {
                    ck.hits.push(j);
                }
            }
        }
        self.check_files(&pid, &paths, &fps, ent, &mut ck);
        // the project's instruction files a cloud CLI may load by itself (the known gap: the CLI adds them, not Vabrik)
        let mut deny_reads: Vec<String> = vec![];
        if kind == "prompt" {
            let work = p["workDir"].as_str().filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(&cwd));
            let inst: Vec<String> = instruction_files(&work).iter().map(|x| x.to_string_lossy().into_owned()).collect();
            if !inst.is_empty() {
                let allowed = crate::policies::file_value(&self.cfg, &pid, "cliInstructions") == json!(true);
                let how = can_disable_instructions(&prov);
                let loaded = allowed || how.is_none();
                let mut ic = Checked { files: vec![], hits: vec![] };
                if loaded {
                    self.check_files(&pid, &inst, &fps, ent, &mut ic);
                } else {
                    ic.files = inst.iter().map(|x| json!({"path": x, "note": "present, not loaded"})).collect();
                }
                let key = format!("{}|{}|{}", pid, prov, work.display());
                let sig = format!("{}{:?}", loaded, ic.files.iter().map(|f| format!("{}{}", str_of(f, "path"), str_of(f, "sha"))).collect::<Vec<_>>());
                let changed = {
                    let mut m = self.egress_seen.lock().unwrap_or_else(|e| e.into_inner());
                    m.insert(key, sig.clone()).as_deref() != Some(sig.as_str())
                };
                let note = match (allowed, how) {
                    (true, _) => "the project's policy lets cloud CLIs load project instruction files: the CLI may send these with the turn".to_string(),
                    (false, Some(h)) => format!("not loaded: Vabrik passed {} (policy: cloud CLIs may not load project instruction files)", h),
                    (false, None) => "the policy says not to load them, but this CLI has no flag to stop it: it may send these on its own (scanned like any file)".to_string(),
                };
                if changed {
                    let names = inst.join("\n");
                    self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, &prov, &model, "cli-context", &names, 0, ic.files.clone(), ic.hits.clone(), if loaded { "may-send" } else { "not-loaded" }, &note);
                }
                ck.hits.extend(ic.hits);
                if loaded {
                    ck.files.extend(ic.files);
                }
            }
            // Claude reads files in its folder without asking: every flagged file is denied for this turn, unless the owner let it
            // go. A file that has something like a key inside is asked about once (folder_ask); one whose name says that it holds
            // keys (.env) is kept back without a card. Auto+ holds nothing back: what a step showed is told afterwards
            if p["scanFolder"] == json!(true) {
                let root = PathBuf::from(&cwd);
                let plus = {
                    let c = self.lock();
                    c.lives.get(&lid).is_some_and(|l| self.plus_now(&c, l))
                };
                let (found, all) = if plus { (vec![], true) } else { scan_folder(&root, ent) };
                // (said once in a chat: what is not looked through can still be read)
                if !all && self.egress_seen.lock().unwrap_or_else(|e| e.into_inner()).insert(format!("part|{}|{}", sid.as_deref().unwrap_or(""), cwd), "said".into()).is_none() {
                    self.emit(json!({"t": "notice", "sid": sid, "level": "info", "text": format!("This folder holds more than Vabrik looks through for keys before {} reads in it, so a key inside a file may be missed. Files that are named like keys stay closed.", crate::projects::provider_name(&prov))}));
                }
                let ok = self.folder_ask(lid, &pid, &prov, &label, &role, &cwd, &found);
                let allow_next: Vec<Value> = self.lock().projects.recs.get(&pid).and_then(|r| r["egressAllowNext"].as_array().cloned()).unwrap_or_default();
                let mut withheld = vec![];
                let mut used = vec![];
                for (rel, f, hits) in found {
                    let mut hs: Vec<Value> = hits.iter().map(|h| hit_json(h, &rel)).collect();
                    if let Some(why) = f.name_rule {
                        hs.push(name_hit_json(&rel, why));
                    }
                    hs.retain(|h| !ok.contains(str_of(h, "fp")));
                    if hs.is_empty() {
                        continue;
                    }
                    if allow_next.iter().any(|a| same_path(Path::new(str_of(a, "path")), Path::new(&f.path)) && str_of(a, "sha") == f.sha) {
                        used.push(f.path.clone());
                        continue;
                    }
                    self.keep_blob(&pid, &f);
                    deny_reads.push(rel.clone());
                    withheld.push(json!({"path": f.path, "rel": rel, "sha": f.sha, "bytes": f.bytes, "hits": hs}));
                }
                if !used.is_empty() {
                    let _ = self.with_proj(&pid, |r| {
                        if let Some(a) = r["egressAllowNext"].as_array_mut() {
                            a.retain(|x| !used.iter().any(|u| same_path(Path::new(str_of(x, "path")), Path::new(u))));
                        }
                        Ok(())
                    });
                }
                let _ = self.with_proj(&pid, |r| {
                    r["egressWithheld"] = json!({"at": now_ms(), "provider": prov, "folder": cwd, "files": withheld});
                    Ok(())
                });
                if !withheld.is_empty() {
                    let key = format!("w|{}|{}", pid, cwd);
                    let sig = withheld.iter().map(|w| format!("{}{}", str_of(w, "rel"), str_of(w, "sha"))).collect::<Vec<_>>().join(",");
                    let changed = self.egress_seen.lock().unwrap_or_else(|e| e.into_inner()).insert(key, sig.clone()).as_deref() != Some(sig.as_str());
                    if changed {
                        let hs: Vec<Value> = withheld.iter().flat_map(|w| w["hits"].as_array().cloned().unwrap_or_default()).collect();
                        let fs: Vec<Value> = withheld.iter().map(|w| json!({"path": w["path"], "sha": w["sha"], "bytes": w["bytes"]})).collect();
                        self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, &prov, &model, "withheld", &deny_reads.join("\n"), 0, fs, hs, "withheld", "files the scan flagged in the role's folder: Read denied for them (Allow once or False positive under Records, Sent to companies)");
                    }
                }
            }
        }
        // one hit per matched text (a file's text and the same file in the send are one finding)
        let mut seen = HashSet::new();
        ck.hits.retain(|h| seen.insert(str_of(h, "fp").to_string()));
        let mut decision = "sent".to_string();
        if !ck.hits.is_empty() {
            decision = match self.secrets_card(lid, &pid, &prov, &label, &role, &kind, &ck.hits, &ck.files, bytes, &cwd).as_str() {
                "allow" => "allowed-once".into(),
                "auto+" => "auto+".into(),
                "fp" => "false-positive".into(),
                _ => "blocked".into(),
            };
        }
        let n = self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, &prov, &model, &kind, &text, bytes, ck.files.clone(), ck.hits.clone(), &decision, "");
        if let Some(sys) = p["system"].as_str().filter(|s| !s.is_empty()) {
            if decision != "blocked" {
                self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, &prov, &model, "system", sys, sys.len() as u64, vec![], vec![], "sent", "standing instructions (sent because they changed)");
            }
        }
        if decision == "blocked" {
            let why: Vec<String> = ck.hits.iter().take(4).map(|h| format!("{} ({}) in {}", str_of(h, "label"), str_of(h, "masked"), str_of(h, "where"))).collect();
            return json!({"allow": false, "secrets": true, "n": n, "reason": format!("Vabrik's secrets scan blocked this send to {}: {}. The owner kept it blocked.", crate::projects::provider_name(&prov), why.join("; "))});
        }
        json!({"allow": true, "n": n, "denyReads": deny_reads, "decision": decision})
    }

    /// a Vabrik tool result on its way to a cloud child: scanned like a send (a sub-agent's report may carry what a
    /// local model read); a result the owner keeps blocked is replaced by a note
    pub(crate) fn egress_tool_result(self: &Arc<Self>, lid: u64, res: Value) -> Value {
        self.egress_tool_shown(lid, res, "")
    }
    /// the same with words that text recognition read, which are looked through for keys in pieces too
    fn egress_tool_shown(self: &Arc<Self>, lid: u64, mut res: Value, shown: &str) -> Value {
        let Some((pid, role, sub, sid, prov, model, cwd)) = self.egress_who(lid) else { return res };
        if !crate::projects::is_cloud_provider(&prov) || prov == crate::service::PROVIDER {
            return res;
        }
        let text = str_of(&res, "text").to_string();
        let label = crate::projects::cloud_label(&prov, &model);
        if self.provider_off(&pid, &prov) {
            self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, &prov, &model, "tool-result", &text, text.len() as u64, vec![], vec![], "provider-off", "");
            res["text"] = json!(format!("(Vabrik: {} is switched off for this project; the tool result was not sent.)", crate::projects::provider_name(&prov)));
            res["isError"] = json!(true);
            return res;
        }
        let mut fps = self.fps_of(&pid);
        fps.extend(self.let_go(lid, &pid, &prov));
        let ent = self.entropy_of(&pid);
        let found = scan_text(&text, ent);
        let drawn = scan_picture(shown).into_iter().filter(|h| !found.iter().any(|f| f.rule == h.rule)).collect::<Vec<_>>();
        let hits: Vec<Value> = found.iter().map(|h| hit_json(h, "tool result")).chain(drawn.iter().map(|h| hit_json(h, "words read from a picture"))).filter(|j| !fps.contains(str_of(j, "fp"))).collect();
        let mut decision = "sent".to_string();
        if !hits.is_empty() {
            decision = match self.secrets_card(lid, &pid, &prov, &label, &role, "tool-result", &hits, &[], text.len() as u64, &cwd).as_str() {
                "allow" => "allowed-once".into(),
                "auto+" => "auto+".into(),
                "fp" => "false-positive".into(),
                _ => "blocked".into(),
            };
        }
        self.egress_log(&pid, sid.as_deref(), sub.as_deref(), &role, &prov, &model, "tool-result", &text, text.len() as u64, vec![], hits.clone(), &decision, "a Vabrik tool result");
        if decision == "blocked" {
            res["text"] = json!(format!("(Vabrik withheld this tool result: its secrets scan found {} and the owner kept it from {}. Ask the owner how to proceed.)", hits.iter().map(|h| str_of(h, "label").to_string()).collect::<Vec<_>>().join(", "), crate::projects::provider_name(&prov)));
            res["isError"] = json!(true);
        }
        res
    }

    /// a send the adapter reports after the fact (the CLI's own tool results, a command's output): logged, its files hashed,
    /// and scanned so the owner learns if something got past the checks
    pub(crate) fn record_egress(self: &Arc<Self>, kind: &LiveKind, card: Option<&str>, sid: Option<&str>, ev: &Value) {
        let (pid, role, sub) = match kind {
            LiveKind::Orch { pid } => (pid.clone(), "architect".to_string(), None),
            LiveKind::Disp { pid, sub, .. } => (pid.clone(), "dispatcher".to_string(), Some(sub.clone())),
            LiveKind::Sub { pid, sub, .. } => {
                let role = self.find_sub(sub).map(|(_, s)| str_of(&s, "role").to_string()).unwrap_or_else(|_| "sub-agent".into());
                (pid.clone(), role, Some(sub.clone()))
            }
            LiveKind::Plain => (crate::chats::PLAIN.to_string(), "chat".to_string(), None),
            LiveKind::Research => return,
        };
        let (prov, model) = card.and_then(|c| c.split_once(':')).map(|(p, m)| (p.to_string(), m.to_string())).unwrap_or(("claude".into(), String::new()));
        let text = str_of(ev, "text").to_string();
        let bytes = ev["bytes"].as_u64().unwrap_or(text.len() as u64);
        let fps = self.fps_of(&pid);
        let ent = self.entropy_of(&pid);
        let mut ck = Checked { files: vec![], hits: vec![] };
        for h in scan_text(&text, ent) {
            let j = hit_json(&h, str_of(ev, "kind"));
            if !fps.contains(str_of(&j, "fp")) {
                ck.hits.push(j);
            }
        }
        let paths: Vec<String> = ev["files"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
        let mut fck = Checked { files: vec![], hits: vec![] };
        self.check_files(&pid, &paths, &fps, ent, &mut fck);
        ck.files = fck.files;
        let decision = if ck.hits.is_empty() { "sent" } else { "seen-after-send" };
        self.egress_log(&pid, sid, sub.as_deref(), &role, &prov, &model, str_of(ev, "kind"), &text, bytes, ck.files, ck.hits.clone(), decision, if ck.hits.is_empty() { "" } else { "sent by the CLI itself before Vabrik could check it" });
        if !ck.hits.is_empty() {
            let key = chat_of(kind, sid).unwrap_or_default();
            // (a random word that the maker's own step showed it is there already: no card about it later in this chat)
            self.sec_gone.lock().unwrap_or_else(|e| e.into_inner()).entry(format!("{}|{}|{}", pid, key, prov)).or_default()
                .extend(ck.hits.iter().filter(|h| h["rule"] == json!("high-entropy")).map(|h| str_of(h, "fp").to_string()));
            let news: Vec<Value> = {
                let mut t = self.sec_told.lock().unwrap_or_else(|e| e.into_inner());
                let t = t.entry(key).or_default();
                ck.hits.iter().filter(|h| t.insert(if h["rule"] == json!("high-entropy") { "high-entropy".into() } else { str_of(h, "fp").to_string() })).cloned().collect()
            };
            if let Some((level, text)) = went_words(&news, crate::projects::provider_name(&prov), pid != crate::chats::PLAIN) {
                self.emit(json!({"t": "notice", "sid": sid, "level": level, "text": text}));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_hex(&[b'a'; 1000]), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }

    /// in code a name is no key; a key in quotes still is one, and so is a password made of words
    #[test]
    fn code_is_no_env_file() {
        let found = |f: &str, t: &str| scan_file(f, t, ENTROPY_DEFAULT).iter().map(|h| h.rule).collect::<Vec<_>>();
        for t in ["    key = SDL_SCANCODE_ESCAPE;", "token = next_token_kind;", "auth: some_handler_name,", "\"key\": \"ui_accept_button\",", "api_key = config->key_of_user_1;"] {
            assert!(found("runtime/shim.c", t).is_empty(), "{t}");
        }
        // (a long name with a number in it, as C headers are full of; one letter out of place, and it is looked at as before)
        for t in ["FN(GDExtensionInt, StringNewWithUtf8CharsAndLen2, const char *text)", "callThisLaterWithVec3AndUtf16Text();"] {
            assert!(found("native/shim.h", t).is_empty(), "{t}");
        }
        for t in ["StringNewWithUtf8CharsXnLen2", "StringNew9Utf8Chars7AndLen2", "StrngNwWthtf8ChrsnddLnq2Bcd"] {
            assert_eq!(found("native/shim.h", t), ["high-entropy"], "{t}");
        }
        // (the same words in a settings file are looked at as before)
        assert_eq!(found("app.env", "TOKEN=next_token_kind"), ["env-secret"]);
        for t in ["api_key = \"k8Vt2LmX9rB4\";", "password = \"correct_horse_battery\";", "DB_SECRET: 'summer-in-the-city'"] {
            assert_eq!(found("a.py", t), ["env-secret"], "{t}");
        }
        assert_eq!(found("a.rs", "key: q8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gA").len(), 1, "a random key without quotes");
        assert_eq!(folder_words(&[json!({"where": "a/x.c"}), json!({"where": "a/x.c"}), json!({"where": "b.txt"})], "Claude"), "x.c, b.txt may hold a secret. May Claude read them?");
    }

    /// what the look through a folder leaves out is told, so that nobody takes it for clean
    #[test]
    fn a_folder_that_was_not_looked_through_whole_says_so() {
        let d = std::env::temp_dir().join(format!("od-scan-{}", crate::util::rand_hex(6)));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "hello").unwrap();
        std::fs::write(d.join("server.pem"), "x").unwrap();
        std::fs::write(d.join("film.bin"), vec![0u8; FILE_MAX as usize + 10]).unwrap();
        let (l, all) = scan_folder(&d, ENTROPY_DEFAULT);
        assert!(all && l.iter().any(|x| x.0 == "server.pem"), "{:?}", l.iter().map(|x| &x.0).collect::<Vec<_>>());
        std::fs::write(d.join("log.txt"), "x".repeat(FILE_MAX as usize + 10)).unwrap();
        assert!(!scan_folder(&d, ENTROPY_DEFAULT).1);
        std::fs::remove_file(d.join("log.txt")).unwrap();
        let deep = (0..14).fold(d.clone(), |p, i| p.join(format!("d{}", i)));
        std::fs::create_dir_all(&deep).unwrap();
        assert!(!scan_folder(&d, ENTROPY_DEFAULT).1);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn another_name_for_the_same_file_is_known() {
        for p in [".env::$DATA", "id_rsa::$DATA", r"sub\.git::$INDEX_ALLOCATION\config", r"a.txt:hidden"] {
            assert!(secret_place(Path::new(p)), "{}", p);
        }
        assert!(secret_name(r"C:\p\.env::$DATA").is_some() && !secret_place(Path::new(r"C:\p\a.txt")));
    }
    #[test]
    fn scan_finds_and_masks() {
        let t = "config:\nAWS=AKIAIOSFODNN7EXAMPLE\ntoken ghp_abcdefghijklmnopqrstuvwxyz0123456789 end\nOPENAI_API_KEY=sk-proj-AbCdEf0123456789xyzXYZ\n-----BEGIN RSA PRIVATE KEY-----\nMIIabc\n-----END RSA PRIVATE KEY-----\n";
        let h = scan_text(t, ENTROPY_DEFAULT);
        let rules: Vec<&str> = h.iter().map(|x| x.rule).collect();
        assert!(rules.contains(&"aws-access-key") && rules.contains(&"github-token") && rules.contains(&"private-key"), "{:?}", rules);
        assert!(rules.contains(&"env-secret") || rules.contains(&"openai-key"), "{:?}", rules);
        let m = mask("ghp_abcdefghijklmnopqrstuvwxyz0123456789");
        assert!(m.starts_with("ghp_") && m.ends_with("89") && !m.contains("abcdef"));
        // ordinary code and text: nothing
        let ok = "let token = get_token();\nfn main() { println!(\"hello\"); }\ncommit 3f2a9c1e5b7d4f6a8c0e2b4d6f8a0c2e4b6d8f0a\npassword: process.env.PASSWORD\nAPI_KEY=changeme\nThisIsAnOrdinaryCamelCaseIdentifierName\n";
        assert!(scan_text(ok, ENTROPY_DEFAULT).is_empty(), "{:?}", scan_text(ok, ENTROPY_DEFAULT).iter().map(|x| (x.rule, x.text.clone())).collect::<Vec<_>>());
        // the words of a picture: a key in pieces, one with a misread letter, a key block without its dashes, at the end of a line
        let found = |t: &str| scan_picture(t).iter().map(|h| h.rule).collect::<Vec<_>>();
        for (t, rule) in [
            ("token = ghp_aB3dE5fG7hJ9kL1 mN3pQ5rS7tU9v\\A", "github-token"),
            ("key:\nAKIAQWERTYUP ASDFGHJK", "aws-access-key"),
            ("sk-ant-api03-Ab12 Cd34Ef56\nGh78", "anthropic-key"),
            ("BEGIN RSA PRIVATE KEY\nMIIabc", "private-key"),
            ("- Begin Private Key -", "private-key"),
            ("my notes\nghp_aB3dE5fG7h\nJ9kL1mN3pQ5r\nS7tU9vW1xY\nplease keep it safe, says Anna", "github-token"),
        ] {
            assert!(scan_text(t, ENTROPY_DEFAULT).iter().all(|h| h.rule != rule) && found(t) == [rule], "{} {:?}", t, found(t));
        }
        // told at the line it begins in, and a second key right after the first is a hit of its own
        // a table: a key broken within its row, and one that goes on in the row below
        assert_eq!(found("token | ghp_aB3dE5fG7h | J9kL1mN3pQ5r"), ["github-token"]);
        let l = scan_picture("Keys\nfor the shop | ghp_aB3dE5fG7h\nand the mill | J9kL1mN3pQ5rS7tU\nMay | 25578");
        assert_eq!(l.iter().map(|h| (h.rule, h.line)).collect::<Vec<_>>(), [("github-token", 2)]);
        assert!(found("January | 25578\nFebruary |\nMarch | 26652").is_empty());
        let two = scan_picture("my notes\nghp_aB3dE5fG7h\nJ9kL1mN3pQ5r\nAKIAQWERTYUP ASDFGHJK\nthe end");
        assert_eq!(two.iter().map(|h| (h.rule, h.line)).collect::<Vec<_>>(), [("github-token", 2), ("aws-access-key", 4)]);
        for t in ["sk-learn and other tools for everyone in 2026", "We use sk-learn for this, and sk-image version 2 for the pictures of 1999.", "eyJust look at this: a word that begins like a token, in 24 plain words", "It was eyJafjallajokull that erupted in 2010 and closed the sky", "a risk-1234567890123456789 number", "AKIA is a name", "hf_ models are many and all of them are free", "sk- JavaScript is a language of 1995 or so", "Begin with your own key, a private one", "eyJ"] {
            assert!(found(t).is_empty(), "{} {:?}", t, found(t));
        }
        // high entropy
        let found = |t: &str| scan_text(t, ENTROPY_DEFAULT).into_iter().map(|h| h.rule).collect::<Vec<_>>();
        // what a download from GitHub, a lock file and a build say, and a public key: long mixed words, and none of them a secret
        for t in [
            "Location: https://release-assets.githubusercontent.com/github-production-release-asset/43201984/7f?sp=r&sv=2018-11-09&sig=mZ4Qd7Rk2Vx9Lp3Tb8Nw5Yc1Hf6Jg0Ks%2B&jwt=eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.eyJpc3MiOiJnaXRodWIuY29tIiwiYXVkIjoicmVsZWFzZSJ9.Zk3VxL0pR7mN2kW9yB4cF6hJ1sD5gAq8Zt3VxL0pR7m&rscd=attachment",
            "  \"node_id\": \"RA_kwDOAhR2cs4Kx9Lm\",\n  \"node_id\": \"MDEyOlJlbGVhc2VBc3NldDQ1Njc4OTA=\",",
            "ETag: W/\"q8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gA\"",
            "x-github-request-id: C1A2:2E41F7:1C09A2B:1D3F4E5:676F1B2C",
            "\"integrity\": \"sha512-ma47ABeUiTsmG4McKDtGCgQSiTCatM97Mlbn13K42N1kPSFE14oN3Zq8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5g==\",",
            "golang.org/x/sys v0.21.0 h1:rF+pYz3DAGSQAxAu1CbC7catZg4ebC8UIeIhKxBZvws=",
            "SHA256:q8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gAq8Zt3VxL0pR github.com",
            "undefined symbol: _ZNSt6vectorIN4llvm5ValueESaIS1_EE9push_backERKS1_2",
            "x86_64-w64-mingw32-gcc-14.2.0-release-posix-seh-ucrt-rt_v12-rev2.7z  winlibs-x86_64-posix-seh-gcc-15.1.0-mingw-w64ucrt-13.0.0-r2-LLVM",
            "GetProcAddressForCaller32W2 MicrosoftEdgeWebView2RuntimeInstallerX64 vcruntime140_1_threads_Release2026",
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl you@pc",
            "-----BEGIN CERTIFICATE-----\nMIIDdzCCAl+gAwIBAgIEAgAAuTANBgkqhkiG9w0BAQUFADBaMQswCQYDVQQGEwJJ\nRTESMBAGA1UEChMJQmFsdGltb3JlMRMwEQYDVQQLEwpDeWJlclRydXN0MSIwIAYD\n-----END CERTIFICATE-----",
        ] {
            assert!(found(t).is_empty(), "{} {:?}", t, scan_text(t, ENTROPY_DEFAULT).iter().map(|h| (h.rule, h.text.clone())).collect::<Vec<_>>());
        }
        // and the same words are still found where a secret would stand: beside a checksum, after a public block, in another address
        for (t, rule) in [
            ("key q8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gA", "high-entropy"),
            ("integrity ok, the word is q8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gA", "high-entropy"),
            ("-----BEGIN CERTIFICATE-----\nMIIDdzCCAl\n-----END CERTIFICATE-----\nq8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gA", "high-entropy"),
            ("-----BEGIN CERTIFICATE-----\nMIIDdzCCAl\nand then the word\nq8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gA", "high-entropy"),
            ("-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQ\n-----END OPENSSH PRIVATE KEY-----", "private-key"),
            ("https://example.com/?u=https://objects.githubusercontent.com/ q8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gA", "high-entropy"),
            ("https://evil.example/?jwt=eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.eyJpc3MiOiJnaXRodWIuY29tIiwiYXVkIjoicmVsZWFzZSJ9.Zk3VxL0pR7mN2kW9yB4cF6hJ1sD5gA", "jwt"),
            ("https://objects.githubusercontent.com/x?t=ghp_aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3zA5", "github-token"),
            ("\"integrity\": \"ghp_aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3zA5\"", "github-token"),
        ] {
            assert_eq!(found(t), [rule], "{}", t);
        }
        // a few MB of such words, with and without lines, are looked through in no time
        for end in ["\n", "+"] {
            let big = format!("q8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gA{}ä ", end).repeat(60_000);
            let at = std::time::Instant::now();
            assert_eq!(found(&big).len(), 60_000);
            assert!(at.elapsed().as_secs() < 20, "{:?}", at.elapsed());
        }
        // (put together here: no such key stands in the source)
        let j = |a: &str, b: &str| format!("{}{}", a, std::hint::black_box(b));
        let (hex, pw) = (j("3f9a07c1e4b85d26", "0f7ae19c5b3d4821"), j("Tr0ub4", "dor-3x"));
        for (t, rule) in [
            (format!("DB is postgres://app:{}@db.example/shop", pw), "url-password"),
            (format!("DATABASE_URL=mongodb+srv://app:{}@db.example/shop", pw), "url-password"),
            (format!("https://someone:{}@github.com", hex), "url-password"),
            (format!("https://{}@github.com/a/b.git", hex), "url-password"),
            (format!("{}_v1_{}{}", "dop", hex, hex), "digitalocean-token"),
            (format!("{}at_{}", "shp", hex), "shopify-token"),
            (format!("{}sib-{}{}-aB3dE5fG7h", "xkey", hex, hex), "brevo-key"),
            (format!("S{}{}", "K", hex), "twilio-key"),
            (format!("curl -H 'Authorization: Basic {}'", crate::attach::base64(format!("app:{}", pw).as_bytes())), "sign-in"),
            (format!("Authorization: Bearer {}deadbeef", hex), "sign-in"),
            (format!("machine api.example login app password {}", pw), "sign-in"),
            (format!("  \"password\": \"{}\",", pw), "env-secret"),
            (format!("{{\"user\":\"app\",\"api_key\":\"{}\"}}", &hex[..20]), "env-secret"),
            (format!("Passwort: {}", pw), "env-secret"),
        ] {
            assert_eq!(found(&t), [rule], "{}", t);
        }
        for t in [
            "postgres://postgres:postgres@localhost:5432/app", "postgres://user:password@db/app", "https://user:${TOKEN}@github.com/a/b", "redis://default:<password>@host", "https://example.com:8080/a@b", "ssh://git@github.com/a/b.git",
            "Send it as Authorization: Bearer YOUR_ACCESS_TOKEN_12345", "The Basic authentication1234 of it", "a bearer of good news and more", "login page password forgotten?", "please login with password authentication",
            "{\"key\": \"ctrl+shift+alt+p2\", \"command\": \"x\"}", "\"token_type\": \"access-token-2\"", "\"passwordLabel\": \"Password\"", "\"next_token\": \"page-number-2026\"", "SKU 12345678", "\"password\": \"your-password-here1\"",
        ] {
            assert!(found(t).is_empty(), "{} {:?}", t, scan_text(t, ENTROPY_DEFAULT).iter().map(|h| (h.rule, h.text.clone())).collect::<Vec<_>>());
        }
        // a made-up key of letters and digits is found as often as before (one in 300 may read like words)
        let (mut seed, mut all, mut missed, mut named) = (0x2545_F491_4F6C_DD1Du64, 0, 0, 0);
        for n in 0..4_000 {
            let t: String = (0..[24, 32, 40, 64][n % 4])
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"[(seed >> 33) as usize % 62] as char
                })
                .collect();
            if t.bytes().any(|b| b.is_ascii_digit()) && entropy(&t) >= ENTROPY_DEFAULT.min(0.85 * (t.len() as f64).log2()) {
                all += 1;
                missed += usize::from(worded(&t) >= 0.7 || a_name(&t));
                named += usize::from(a_name(&t));
            }
        }
        assert!(all > 3_500 && missed * 300 <= all && named == 0, "{} of {}, {}", missed, all, named);
        // what the chat hears about a send that already happened
        let hit = |rule: &str, label: &str| json!({"rule": rule, "label": label, "masked": "ab***cd"});
        let (lv, t) = went_words(&[hit("high-entropy", "random-looking text"), hit("github-token", "GitHub token")], "Claude", true).unwrap();
        assert!(lv == "error" && t.contains("GitHub token (ab***cd)") && !t.contains("high-entropy"), "{}", t);
        assert!(went_words(&[hit("high-entropy", "x")], "Claude", false).is_some_and(|(lv, t)| lv == "info" && !t.contains("Records")) && went_words(&[], "Claude", true).is_none());
        let he = scan_text("blob: q8Zt3VxL0pR7mN2kW9yB4cF6hJ1sD5gA", ENTROPY_DEFAULT);
        assert_eq!(he.first().map(|x| x.rule), Some("high-entropy"));
        assert_eq!(secret_name(r"C:\p\.env"), Some(".env file"));
        assert_eq!(secret_name(r"C:\p\.env.example"), None);
        assert_eq!(secret_name("keys/id_ed25519.pub"), None);
        assert!(["state/claude/.credentials.json", "state/claude-0f9a1b/.claude.json", "devin/credentials.toml"].iter().all(|f| secret_name(f).is_some()));
        assert!(secret_name("secrets.example.txt").is_none() && secret_name("secrets.txt").is_some() && secret_name("example.pem").is_some());
        assert!(secret_name("secretary.txt").is_none() && secret_name("The secretary's secret.txt").is_some() && secret_name("client_secrets.json").is_some() && secret_name("secretkey.txt").is_some());
        assert!(secret_name("deploy/server.pem").is_some());
        assert_ne!(fingerprint("x", "a"), fingerprint("x", "b"));
    }
}
