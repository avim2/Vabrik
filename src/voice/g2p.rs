// Text -> phonemes for Kokoro (misaki's phoneme set). A Rust port of the lexicon side of misaki's English G2P: the
// us_gold and us_silver dictionaries (Apache-2.0, hexgrad/misaki), suffix rules for -s / -ed / -ing / 's, letter names for
// acronyms, a number normaliser, compound splitting into dictionary words and, for anything left, simple English
// letter-to-sound rules. No espeak-ng (the owner left it out); no process is started and nothing leaves the PC.
use std::collections::HashMap;
use std::path::Path;

pub struct G2p {
    lex: HashMap<String, String>,
    /// the owner's "say it like" list: word (lower case) -> respelling, itself read through this G2P
    respell: HashMap<String, String>,
}

/// built in: names Vabrik says often that no dictionary has (respellings, read by the rules below)
const BUILTIN_RESPELL: &[(&str, &str)] = &[("qwen", "kwen"), ("kokoro", "koh koh roh"), ("agy", "A G Y"), ("odlink", "O D link"), ("llama", "lahma")];

impl G2p {
    pub fn load(dir: &Path) -> Result<G2p, String> {
        let mut lex: HashMap<String, String> = HashMap::with_capacity(190_000);
        // silver first, gold over it
        for f in ["us_silver.json", "us_gold.json"] {
            let p = dir.join(f);
            let s = std::fs::read_to_string(&p).map_err(|e| format!("{}: {}", p.display(), e))?;
            let v: serde_json::Value = serde_json::from_str(&s).map_err(|e| format!("{}: {}", p.display(), e))?;
            let Some(m) = v.as_object() else { return Err(format!("{}: not an object", p.display())) };
            for (k, x) in m {
                let ph = match x {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Object(o) => o.get("DEFAULT").and_then(|d| d.as_str()).map(String::from),
                    _ => None,
                };
                if let Some(ph) = ph {
                    lex.insert(k.clone(), ph);
                }
            }
        }
        let mut g = G2p { lex, respell: HashMap::new() };
        for (w, r) in BUILTIN_RESPELL {
            g.respell.insert(w.to_string(), r.to_string());
        }
        Ok(g)
    }

    /// the owner's list, lines "word = respelling"
    pub fn set_respellings(&mut self, text: &str) {
        for (w, r) in BUILTIN_RESPELL {
            self.respell.insert(w.to_string(), r.to_string());
        }
        for line in text.lines() {
            if let Some((w, r)) = line.split_once('=') {
                let (w, r) = (w.trim().to_lowercase(), r.trim().to_string());
                if !w.is_empty() && !r.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '\'' || c == '-') {
                    self.respell.insert(w, r);
                }
            }
        }
    }

    pub fn lexicon_len(&self) -> usize {
        self.lex.len()
    }

    /// a whole sentence -> phoneme string (words separated by spaces, punctuation kept)
    pub fn phonemize(&self, text: &str) -> String {
        let norm = normalize(text);
        let toks = tokenize(&norm);
        let mut out = String::new();
        for (i, t) in toks.iter().enumerate() {
            match t {
                Tok::Punct(c) => {
                    // a dash or ellipsis is a pause with spaces around; other marks stick to the word before them
                    if (*c == '—' || *c == '…' || *c == '(' || *c == '“' || *c == '"') && !out.is_empty() && !out.ends_with(' ') {
                        out.push(' ');
                    }
                    out.push(*c);
                }
                Tok::Word(w) => {
                    let next = toks[i + 1..].iter().find_map(|t| if let Tok::Word(n) = t { Some(n.as_str()) } else { None });
                    let ph = self.word(w, next, 0);
                    if ph.is_empty() {
                        continue;
                    }
                    if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('(') && !out.ends_with('“') {
                        out.push(' ');
                    }
                    out.push_str(&ph);
                }
            }
        }
        out.trim().to_string()
    }

    fn get(&self, w: &str) -> Option<String> {
        if let Some(p) = self.lex.get(w) {
            return Some(p.clone());
        }
        let lower = w.to_lowercase();
        if let Some(p) = self.lex.get(&lower) {
            return Some(p.clone());
        }
        let mut cap: String = lower.chars().take(1).flat_map(|c| c.to_uppercase()).collect();
        cap.extend(lower.chars().skip(1));
        self.lex.get(&cap).cloned()
    }

    /// one word (letters, digits, apostrophes, hyphens) -> phonemes
    pub fn word(&self, w: &str, next: Option<&str>, depth: u32) -> String {
        if depth > 3 || w.is_empty() {
            return String::new();
        }
        let lower = w.to_lowercase();
        // function words the way misaki says them in running speech
        match lower.as_str() {
            "the" => return if next.map(starts_with_vowel_sound).unwrap_or(false) { "ði".into() } else { "ðə".into() },
            "a" if w == "a" => return "ɐ".into(),
            "an" => return "ən".into(),
            _ => {}
        }
        if let Some(r) = self.respell.get(&lower) {
            let parts: Vec<String> = r.split_whitespace().map(|p| self.word(p, None, depth + 1)).filter(|s| !s.is_empty()).collect();
            return join_compound(&parts);
        }
        // acronyms: all capitals (2-6 letters) that the dictionary does not know as written are spelled
        let letters: Vec<char> = w.chars().collect();
        let all_caps = letters.len() >= 2 && letters.len() <= 6 && letters.iter().all(|c| c.is_ascii_uppercase());
        if all_caps {
            if let Some(p) = self.lex.get(w) {
                return p.clone();
            }
            return self.spell(w);
        }
        if let Some(p) = self.get(w) {
            return p;
        }
        // plural acronyms ("GPUs")
        if letters.len() >= 3 && w.ends_with('s') && w[..w.len() - 1].chars().all(|c| c.is_ascii_uppercase()) {
            return format!("{}z", self.spell(&w[..w.len() - 1]));
        }
        if w.contains('-') {
            let parts: Vec<String> = w.split('-').filter(|p| !p.is_empty()).map(|p| self.word(p, None, depth + 1)).collect();
            return join_compound(&parts);
        }
        if let Some(p) = self.suffixed(&lower) {
            return p;
        }
        if lower.chars().all(|c| c.is_ascii_digit()) {
            return self.word(&number_words(&lower), None, depth + 1);
        }
        let clean: String = lower.chars().filter(|c| c.is_ascii_alphabetic()).collect();
        if clean.is_empty() {
            return String::new();
        }
        if clean != lower {
            if let Some(p) = self.get(&clean) {
                return p;
            }
        }
        if let Some(parts) = self.split_compound(&clean) {
            return join_compound(&parts);
        }
        lts(&clean)
    }

    /// letter names from the dictionary ("GPU" -> G P U), one stress at the end
    pub fn spell(&self, w: &str) -> String {
        let parts: Vec<String> = w.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| {
            let k = c.to_ascii_uppercase().to_string();
            if c.is_ascii_digit() {
                return self.word(&number_words(&k), None, 2);
            }
            self.lex.get(&k).cloned().unwrap_or_default()
        }).collect();
        let n = parts.len();
        let mut out = String::new();
        for (i, p) in parts.iter().enumerate() {
            if i + 1 < n {
                out.push_str(&p.replace('ˈ', "ˌ"));
            } else {
                out.push_str(p);
            }
        }
        out
    }

    /// misaki's stem rules: -s/-es, 's, -ed, -ing, -ly, -er on a word the dictionary knows
    fn suffixed(&self, w: &str) -> Option<String> {
        let voiceless = |p: &str| p.chars().last().map(|c| "ptkfθ".contains(c)).unwrap_or(false);
        let sibilant = |p: &str| p.chars().last().map(|c| "szʃʒʧʤ".contains(c)).unwrap_or(false);
        let s_form = |p: String| -> String {
            if sibilant(&p) {
                p + "ᵻz"
            } else if voiceless(&p) {
                p + "s"
            } else {
                p + "z"
            }
        };
        if let Some(stem) = w.strip_suffix("'s").or_else(|| w.strip_suffix("’s")) {
            if let Some(p) = self.get(stem) {
                return Some(s_form(p));
            }
        }
        if w.len() > 3 {
            if let Some(stem) = w.strip_suffix('s') {
                if !stem.ends_with('s') {
                    if let Some(p) = self.get(stem) {
                        return Some(s_form(p));
                    }
                }
                if let Some(stem2) = w.strip_suffix("es") {
                    if let Some(p) = self.get(stem2) {
                        return Some(s_form(p));
                    }
                }
                if let Some(stem3) = w.strip_suffix("ies") {
                    if let Some(p) = self.get(&format!("{}y", stem3)) {
                        return Some(s_form(p));
                    }
                }
            }
        }
        if w.len() > 4 {
            if let Some(stem) = w.strip_suffix("ed") {
                let cands = [stem.to_string(), format!("{}e", stem), undouble(stem), stem.strip_suffix('i').map(|s| format!("{}y", s)).unwrap_or_default()];
                for c in cands.iter().filter(|c| !c.is_empty()) {
                    if let Some(p) = self.get(c) {
                        let last = p.chars().last().unwrap_or(' ');
                        return Some(if "td".contains(last) {
                            p + "ᵻd"
                        } else if "ptkfθʃsʧ".contains(last) {
                            p + "t"
                        } else {
                            p + "d"
                        });
                    }
                }
            }
            if let Some(stem) = w.strip_suffix("ing") {
                let cands = [stem.to_string(), format!("{}e", stem), undouble(stem)];
                for c in cands.iter().filter(|c| !c.is_empty()) {
                    if let Some(p) = self.get(c) {
                        return Some(p + "ɪŋ");
                    }
                }
            }
            if let Some(stem) = w.strip_suffix("ly") {
                if let Some(p) = self.get(stem) {
                    return Some(p + "li");
                }
            }
            if let Some(stem) = w.strip_suffix("er") {
                for c in [stem.to_string(), format!("{}e", stem), undouble(stem)] {
                    if let Some(p) = self.get(&c) {
                        return Some(p + "əɹ");
                    }
                }
            }
        }
        None
    }

    /// "llamaserver" -> llama + server: the fewest dictionary words of 3+ letters that make up the word
    fn split_compound(&self, w: &str) -> Option<Vec<String>> {
        let b = w.as_bytes();
        let n = b.len();
        if n < 6 || n > 40 {
            return None;
        }
        let mut best: Vec<Option<(usize, usize)>> = vec![None; n + 1]; // (pieces, previous cut)
        best[0] = Some((0, 0));
        for i in 0..n {
            let Some((k, _)) = best[i] else { continue };
            for j in (i + 3)..=n {
                let piece = &w[i..j];
                if self.lex.contains_key(piece) {
                    let cand = (k + 1, i);
                    if best[j].map(|(bk, _)| cand.0 < bk).unwrap_or(true) {
                        best[j] = Some(cand);
                    }
                }
            }
        }
        let (k, _) = best[n]?;
        if k < 2 || k > 3 {
            return None;
        }
        let mut cuts = vec![n];
        let mut j = n;
        while j > 0 {
            let (_, i) = best[j]?;
            cuts.push(i);
            j = i;
        }
        cuts.reverse();
        Some(cuts.windows(2).map(|c| self.lex.get(&w[c[0]..c[1]]).cloned().unwrap_or_default()).collect())
    }
}

fn undouble(stem: &str) -> String {
    let b = stem.as_bytes();
    if b.len() >= 3 && b[b.len() - 1] == b[b.len() - 2] {
        stem[..stem.len() - 1].to_string()
    } else {
        String::new()
    }
}

/// parts of one word: the first keeps its primary stress, later primaries become secondary
fn join_compound(parts: &[String]) -> String {
    let mut out = String::new();
    let mut had = false;
    for p in parts {
        if had {
            out.push_str(&p.replace('ˈ', "ˌ"));
        } else {
            out.push_str(p);
        }
        had |= p.contains('ˈ');
    }
    out
}

fn starts_with_vowel_sound(w: &str) -> bool {
    let l = w.to_lowercase();
    if w.len() >= 2 && w.chars().all(|c| c.is_ascii_uppercase()) {
        // acronyms by letter name: A E F H I L M N O R S X start with a vowel sound
        return w.chars().next().map(|c| "AEFHILMNORSX".contains(c)).unwrap_or(false);
    }
    if l.starts_with("hour") || l.starts_with("honest") || l.starts_with("heir") {
        return true;
    }
    if l.starts_with("uni") || l.starts_with("use") || l.starts_with("eu") || l.starts_with("one") {
        return false;
    }
    l.chars().next().map(|c| "aeiou".contains(c)).unwrap_or(false)
}

// ---------------------------------------------------------------- tokens

enum Tok {
    Word(String),
    Punct(char),
}

fn tokenize(s: &str) -> Vec<Tok> {
    let mut v = vec![];
    let mut cur = String::new();
    let flush = |cur: &mut String, v: &mut Vec<Tok>| {
        let w = cur.trim_matches(|c| c == '\'' || c == '-' || c == '’').to_string();
        if !w.is_empty() {
            v.push(Tok::Word(w));
        }
        cur.clear();
    };
    for c in s.chars() {
        if c.is_alphanumeric() || c == '\'' || c == '’' || c == '-' {
            cur.push(if c == '’' { '\'' } else { c });
        } else {
            flush(&mut cur, &mut v);
            let p = match c {
                ';' | ':' | ',' | '.' | '!' | '?' | '—' | '…' | '(' | ')' | '“' | '”' | '"' => Some(c),
                '–' => Some('—'),
                _ => None,
            };
            if let Some(p) = p {
                v.push(Tok::Punct(p));
            }
        }
    }
    flush(&mut cur, &mut v);
    v
}

// ---------------------------------------------------------------- numbers and symbols

const ONES: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];

fn under_1000(n: u64) -> String {
    let mut parts = vec![];
    if n >= 100 {
        parts.push(format!("{} hundred", ONES[(n / 100) as usize]));
    }
    let r = n % 100;
    if r > 0 || n == 0 {
        if r < 20 {
            parts.push(ONES[r as usize].to_string());
        } else if r % 10 == 0 {
            parts.push(TENS[(r / 10) as usize].to_string());
        } else {
            parts.push(format!("{}-{}", TENS[(r / 10) as usize], ONES[(r % 10) as usize]));
        }
    }
    parts.join(" ")
}

/// an integer (digits only) in words
pub fn number_words(digits: &str) -> String {
    let d = digits.trim_start_matches('0');
    if d.is_empty() {
        return "zero".into();
    }
    if d.len() > 15 {
        // long digit strings: one by one
        return digits.chars().map(|c| ONES[c.to_digit(10).unwrap_or(0) as usize]).collect::<Vec<_>>().join(" ");
    }
    let n: u64 = d.parse().unwrap_or(0);
    let mut parts = vec![];
    for (scale, name) in [(1_000_000_000_000u64, "trillion"), (1_000_000_000, "billion"), (1_000_000, "million"), (1_000, "thousand")] {
        if n >= scale && (n / scale) % 1000 > 0 {
            parts.push(format!("{} {}", under_1000((n / scale) % 1000), name));
        }
    }
    if n % 1000 > 0 || parts.is_empty() {
        parts.push(under_1000(n % 1000));
    }
    parts.join(" ")
}

fn year_words(n: u64) -> String {
    if (2000..2010).contains(&n) {
        return number_words(&n.to_string());
    }
    let (hi, lo) = (n / 100, n % 100);
    if lo == 0 {
        return format!("{} hundred", under_1000(hi));
    }
    if lo < 10 {
        return format!("{} oh {}", under_1000(hi), ONES[lo as usize]);
    }
    format!("{} {}", under_1000(hi), under_1000(lo))
}

fn ordinal_words(n: u64) -> String {
    let w = number_words(&n.to_string());
    let (head, last) = match w.rfind(|c| c == ' ' || c == '-') {
        Some(i) => (&w[..=i], &w[i + 1..]),
        None => ("", w.as_str()),
    };
    let o = match last {
        "one" => "first".to_string(),
        "two" => "second".to_string(),
        "three" => "third".to_string(),
        "five" => "fifth".to_string(),
        "eight" => "eighth".to_string(),
        "nine" => "ninth".to_string(),
        "twelve" => "twelfth".to_string(),
        l if l.ends_with('y') => format!("{}ieth", &l[..l.len() - 1]),
        l => format!("{}th", l),
    };
    format!("{}{}", head, o)
}

/// digits, symbols and units into words, before tokenising
pub fn normalize(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 16);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() {
            // a number: digits with , . : inside
            let st = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || ((chars[i] == ',' || chars[i] == '.' || chars[i] == ':') && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())) {
                i += 1;
            }
            let num: String = chars[st..i].iter().collect();
            let money = st > 0 && chars[st - 1] == '$';
            // a following suffix: st nd rd th %, or a letter unit
            let rest: String = chars[i..chars.len().min(i + 2)].iter().collect::<String>().to_lowercase();
            let mut words = if num.contains(':') {
                num.split(':').map(|p| if p == "00" { "o'clock".to_string() } else if p.starts_with('0') && p.len() == 2 { format!("oh {}", number_words(p)) } else { number_words(p) }).collect::<Vec<_>>().join(" ")
            } else if num.matches('.').count() >= 2 {
                // a version: 1.32.0
                num.split('.').map(number_words).collect::<Vec<_>>().join(" point ")
            } else if let Some((a, b)) = num.split_once('.') {
                format!("{} point {}", number_words(&a.replace(',', "")), b.chars().map(|d| ONES[d.to_digit(10).unwrap_or(0) as usize]).collect::<Vec<_>>().join(" "))
            } else {
                let plain = num.replace(',', "");
                let n: u64 = plain.parse().unwrap_or(0);
                if (rest.starts_with("st") || rest.starts_with("nd") || rest.starts_with("rd") || rest.starts_with("th")) && !chars.get(i + 2).map(|c| c.is_alphanumeric()).unwrap_or(false) {
                    i += 2;
                    ordinal_words(n)
                } else if plain.len() == 4 && !num.contains(',') && (1100..2100).contains(&n) && !money {
                    year_words(n)
                } else {
                    number_words(&plain)
                }
            };
            if money {
                words.push_str(if words == "one" { " dollar" } else { " dollars" });
            }
            if i < chars.len() && chars[i] == '%' {
                words.push_str(" percent");
                i += 1;
            }
            out.push(' ');
            out.push_str(&words);
            out.push(' ');
            continue;
        }
        match c {
            '$' => {}
            '&' => out.push_str(" and "),
            '+' => out.push_str(" plus "),
            '=' => out.push_str(" equals "),
            '@' => out.push_str(" at "),
            '%' => out.push_str(" percent "),
            '°' => out.push_str(" degrees "),
            '×' => out.push_str(" times "),
            '/' => out.push(' '),
            '_' => out.push(' '),
            '*' | '#' | '`' | '~' | '<' | '>' | '[' | ']' | '{' | '}' | '|' | '\\' | '^' => out.push(' '),
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------------- letter-to-sound rules (unknown words only)

fn is_v(c: u8) -> bool {
    matches!(c, b'a' | b'e' | b'i' | b'o' | b'u' | b'y')
}

/// simple English spelling rules for a word no dictionary has, into misaki's phoneme set; primary stress on the first
/// vowel. Worse than a dictionary but never silent, never a foreign voice.
pub fn lts(w: &str) -> String {
    let b = w.as_bytes();
    let n = b.len();
    let mut out = String::new();
    let mut stressed = false;
    let mut i = 0;
    let at = |k: usize| -> u8 { if k < n { b[k] } else { 0 } };
    let starts = |k: usize, s: &str| -> bool { w[k.min(n)..].starts_with(s) };
    let vowel = |out: &mut String, ph: &str, stressed: &mut bool| {
        if !*stressed {
            out.push('ˈ');
            *stressed = true;
        }
        out.push_str(ph);
    };
    while i < n {
        let c = b[i];
        // multi-letter graphemes first
        let multi: &[(&str, &str, bool)] = &[
            ("tion", "ʃən", true), ("sion", "ʒən", true), ("ough", "ɔ", true), ("eigh", "A", true), ("igh", "I", true), ("tch", "ʧ", false),
            ("sch", "sk", false), ("ch", "ʧ", false), ("sh", "ʃ", false), ("th", "θ", false), ("ph", "f", false), ("wh", "w", false), ("ck", "k", false),
            ("ng", "ŋ", false), ("qu", "kw", false), ("gh", "", false), ("ee", "i", true), ("ea", "i", true), ("oa", "O", true), ("oo", "u", true),
            ("ou", "W", true), ("oi", "Y", true), ("oy", "Y", true), ("au", "ɔ", true), ("aw", "ɔ", true), ("ai", "A", true), ("ay", "A", true),
            ("ew", "ju", true), ("ue", "u", true), ("ie", "i", true), ("ei", "A", true), ("ey", "A", true), ("ar", "ɑɹ", true), ("or", "ɔɹ", true),
            ("er", "ɜɹ", true), ("ir", "ɜɹ", true), ("ur", "ɜɹ", true),
        ];
        let mut done = false;
        for (g, ph, is_vowel) in multi {
            if starts(i, g) {
                // "kn", "wr" at the start handled below; "ow" depends on position
                let ph: &str = if *g == "er" && i + 2 == n && stressed { "əɹ" } else { ph };
                if *g == "gh" && i == 0 {
                    out.push('ɡ');
                } else if *is_vowel {
                    vowel(&mut out, ph, &mut stressed);
                } else {
                    out.push_str(ph);
                }
                i += g.len();
                done = true;
                break;
            }
        }
        if done {
            continue;
        }
        if i == 0 && (starts(0, "kn") || starts(0, "wr") || starts(0, "gn")) {
            out.push_str(if starts(0, "wr") { "ɹ" } else { "n" });
            i += 2;
            continue;
        }
        if starts(i, "ow") {
            vowel(&mut out, if i + 2 == n { "O" } else { "W" }, &mut stressed);
            i += 2;
            continue;
        }
        if i + 1 < n && b[i + 1] == c && !is_v(c) {
            // double consonant: one sound
            i += 1;
            continue;
        }
        if is_v(c) {
            // y at the start is a consonant
            if c == b'y' && i == 0 {
                out.push('j');
                i += 1;
                continue;
            }
            // silent final e (not the only vowel)
            if c == b'e' && i + 1 == n && i > 0 && out.chars().any(|x| "æɛɪɑʌAiIOuWYɔəɜ".contains(x)) {
                i += 1;
                continue;
            }
            // consonant + le at the end: syllabic l
            if c == b'e' && i + 1 == n && i >= 2 && at(i - 1) == b'l' && !is_v(at(i - 2)) {
                i += 1;
                continue;
            }
            // magic e: vowel + one consonant + e at the end (or before s/d)
            let magic = i + 2 < n && !is_v(at(i + 1)) && at(i + 2) == b'e' && (i + 3 == n || (i + 4 == n && matches!(at(i + 3), b's' | b'd')));
            let open_end = i + 1 == n;
            let ph = match c {
                b'a' => if magic { "A" } else if open_end { "ə" } else { "æ" },
                b'e' => if magic { "i" } else if open_end { "i" } else { "ɛ" },
                b'i' => if magic { "I" } else if open_end { "i" } else { "ɪ" },
                b'o' => if magic || open_end { "O" } else { "ɑ" },
                b'u' => if magic { "u" } else if open_end { "u" } else { "ʌ" },
                _ => if open_end { if stressed { "i" } else { "I" } } else { "ɪ" },
            };
            // unstressed a/o/u in a later syllable reduce to schwa
            let ph = if stressed && !magic && !open_end && matches!(c, b'a' | b'o' | b'u') { "ə" } else { ph };
            vowel(&mut out, ph, &mut stressed);
            i += 1;
            continue;
        }
        let next = at(i + 1);
        let ph: &str = match c {
            b'c' => if matches!(next, b'e' | b'i' | b'y') { "s" } else { "k" },
            b'g' => if matches!(next, b'e' | b'i' | b'y') && i > 0 { "ʤ" } else { "ɡ" },
            b'j' => "ʤ",
            b'q' => "k",
            b'r' => "ɹ",
            b'x' => if i == 0 { "z" } else { "ks" },
            b's' => if i > 0 && i + 1 < n && is_v(at(i - 1)) && is_v(next) { "z" } else if i + 1 == n && i > 0 && !matches!(at(i - 1), b'p' | b't' | b'k' | b'f') { "z" } else { "s" },
            b'l' => if i + 2 == n && next == b'e' && i > 0 && !is_v(at(i - 1)) { "ᵊl" } else { "l" },
            b'b' | b'd' | b'f' | b'h' | b'k' | b'm' | b'n' | b'p' | b't' | b'v' | b'w' | b'z' => &w[i..i + 1],
            _ => "",
        };
        out.push_str(ph);
        i += 1;
    }
    if !stressed && !out.is_empty() {
        // no vowel letters at all ("hmm", "pfft"): say it as letters would be too odd; add a schwa
        out.insert(0, 'ˈ');
        out.push('ə');
    }
    out
}

/// phoneme string -> Kokoro token ids (vocab from config.json); unknown symbols are dropped
pub fn ids(vocab: &HashMap<char, i64>, ph: &str) -> Vec<i64> {
    ph.chars().filter_map(|c| vocab.get(&c).copied()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_and_years() {
        assert_eq!(number_words("0"), "zero");
        assert_eq!(number_words("21"), "twenty-one");
        assert_eq!(number_words("1305"), "one thousand three hundred five");
        assert!(normalize("in 2026").contains("twenty twenty-six"));
        assert!(normalize("3.5%").contains("three point five percent"));
        assert!(normalize("v1.32.0").contains("one point thirty-two point zero"));
        assert!(normalize("the 3rd try").contains("third"));
        assert!(normalize("$5").contains("five dollars"));
    }
    #[test]
    fn letter_rules() {
        assert_eq!(lts("kwen"), "kwˈɛn");
        assert!(lts("bake").contains("ˈA"));
        assert!(lts("glimmer").starts_with("ɡlˈɪm"));
    }
}
