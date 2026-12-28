// The words of a text, in the form in which they are compared: small letters, and the forms of one word as one ("invoices",
// "invoiced" and "invoice"). For find_passages (find.rs) and the memory of a project (known.rs). For English, with the plainest
// endings of German; words of other languages are compared as they stand. No list of words, no model.

/// letters that say little about what a text is about
const COMMON: &[&str] = &[
    "a", "about", "after", "all", "also", "am", "an", "and", "any", "are", "as", "at", "be", "because", "been", "before", "being", "but", "by", "can", "could", "did", "do", "does", "for", "from", "had", "has", "have", "he", "her", "here", "his", "how", "i", "if", "in", "into", "is", "it",
    "its", "me", "more", "most", "my", "no", "not", "of", "on", "one", "or", "our", "out", "over", "she", "should", "so", "some", "such", "than", "that", "the", "their", "them", "then", "there", "these", "they", "this", "those", "to", "up", "us", "was", "we", "were", "what", "when",
    "where", "which", "while", "who", "why", "will", "with", "would", "you", "your", "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einer", "und", "oder", "ist", "sind", "war", "im", "am", "zu", "zum", "zur", "mit", "von", "vom", "auf", "fuer", "für", "nicht", "wie", "wo", "es", "er",
    "sie", "ich", "wir", "auch", "als", "aus", "bei", "nach", "wird", "werden",
];
/// `w`: as each() gives it
pub fn common(w: &str) -> bool {
    static ALL: std::sync::OnceLock<std::collections::HashSet<String>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut l = std::collections::HashSet::new();
        COMMON.iter().for_each(|c| each(c, |w, _, _| drop(l.insert(w.to_string()))));
        l
    })
    .contains(w)
}

/// a letter as it is compared: small, without its accent
fn plain(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ś' | 'š' | 'ş' => 's',
        'ź' | 'ż' | 'ž' => 'z',
        'ł' => 'l',
        'ğ' => 'g',
        'ř' => 'r',
        'ť' => 't',
        'ď' | 'đ' => 'd',
        c => c,
    }
}
fn small(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut l = c.to_lowercase();
    plain(match (l.next(), l.next()) {
        (Some(x), None) => x,
        _ => c,
    })
}
/// writing without blanks between words: each pair of signs counts as a word
fn close_set(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x2ffff | 0x0e00..=0x0e7f)
}

/// a word without its ending, in place. It need not be a word any more: only the same for all the forms
pub fn stem(w: &mut String) {
    if !w.is_ascii() || w.len() < 4 || w.as_bytes().iter().any(|b| !b.is_ascii_lowercase()) {
        return;
    }
    let vowel = |s: &[u8]| s.iter().any(|b| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y'));
    // plural
    if w.ends_with("ies") && w.len() > 4 {
        w.truncate(w.len() - 3);
        w.push('y');
    } else if ["sses", "xes", "zes", "ches", "shes"].iter().any(|e| w.ends_with(e)) {
        w.truncate(w.len() - 2);
    } else if w.ends_with('s') && !["ss", "us", "is"].iter().any(|e| w.ends_with(e)) {
        w.truncate(w.len() - 1);
    }
    // what is done and what was done
    let double = |w: &mut String| {
        let b = w.as_bytes();
        let n = b.len();
        if n > 3 && b[n - 1] == b[n - 2] && !matches!(b[n - 1], b'l' | b's' | b'z' | b'e' | b'o') {
            w.truncate(n - 1);
        }
    };
    let n = w.len();
    if w.ends_with("ing") && n >= 6 && vowel(&w.as_bytes()[..n - 3]) {
        w.truncate(n - 3);
        double(w);
    } else if w.ends_with("ied") && n > 4 {
        w.truncate(n - 3);
        w.push('y');
    } else if w.ends_with("ed") && !w.ends_with("eed") && n >= 5 && vowel(&w.as_bytes()[..n - 2]) {
        w.truncate(n - 2);
        double(w);
    } else if (w.ends_with("tion") || w.ends_with("sion")) && n >= 9 {
        w.truncate(n - 3);
    } else if (w.ends_with("ungen") || w.ends_with("eiten")) && n >= 8 {
        w.truncate(n - 2);
    }
    let n = w.len();
    if n >= 4 && w.ends_with('e') {
        w.truncate(n - 1);
    } else if n >= 4 && w.ends_with('y') && !vowel(&w.as_bytes()[n - 2..n - 1]) {
        w.truncate(n - 1);
        w.push('i');
    }
}

/// every word of a text with the place where it begins. A name made of several words ("openFile", "max_size") gives itself and
/// then its parts, those with `true`
pub fn each(s: &str, mut f: impl FnMut(&str, usize, bool)) {
    let mut w = String::new();
    let mut part = String::new();
    let mut it = s.char_indices().peekable();
    while let Some((a, c)) = it.next() {
        if !c.is_alphanumeric() {
            continue;
        }
        if close_set(c) {
            // pairs of signs, or one that stands alone
            let mut last = c;
            let mut at = a;
            let mut n = 0;
            while let Some((i, d)) = it.next_if(|x| close_set(x.1)) {
                w.clear();
                w.push(last);
                w.push(d);
                f(&w, at, false);
                (last, at, n) = (d, i, n + 1);
            }
            if n == 0 {
                w.clear();
                w.push(c);
                f(&w, a, false);
            }
            continue;
        }
        // the whole name, and where a new word begins in it
        w.clear();
        w.push(small(c));
        let (mut parts, mut from, mut was, mut b) = (0, 0, c, a + c.len_utf8());
        let start = a;
        let mut cuts = [0usize; 12];
        while let Some((i, d)) = it.next_if(|x| (x.1.is_alphanumeric() && !close_set(x.1)) || x.1 == '_') {
            let next = it.peek().map(|x| x.1);
            let new = (was == '_' && d != '_') || (d.is_uppercase() && (was.is_lowercase() || was.is_ascii_digit() || (was.is_uppercase() && next.is_some_and(|n| n.is_lowercase()))));
            if new && parts < cuts.len() {
                cuts[parts] = i;
                parts += 1;
            }
            if d != '_' {
                w.push(small(d));
            }
            was = d;
            b = i + d.len_utf8();
        }
        if parts == 0 {
            stem(&mut w);
            f(&w, start, false);
            continue;
        }
        f(&w, start, false);
        from += start;
        for i in 0..=parts {
            let to = if i < parts { cuts[i] } else { b };
            part.clear();
            part.extend(s[from..to].chars().filter(|c| *c != '_').map(small));
            if !part.is_empty() {
                stem(&mut part);
                f(&part, from, true);
            }
            from = to;
        }
    }
}
/// the words that say what a text is about, each once
pub fn telling(s: &str) -> Vec<String> {
    let mut l: Vec<String> = vec![];
    each(s, |w, _, _| {
        if (w.chars().count() > 1 || !w.is_ascii()) && !common(w) && !l.iter().any(|x| x == w) {
            l.push(w.to_string());
        }
    });
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(s: &str) -> Vec<String> {
        let mut l = vec![];
        each(s, |w, _, _| l.push(w.to_string()));
        l
    }
    #[test]
    fn forms_of_a_word_are_one() {
        for l in [
            "invoice invoices invoiced invoicing", "run runs running", "query queries", "box boxes boxed boxing", "make makes making", "migrate migrates migrated migrating migration", "copy copies copied copying", "call calls called calling", "stop stops stopped stopping", "house houses", "class classes",
            "token tokens", "Rechnung Rechnungen", "connect connects connected connecting connection", "cafe Café CAFÉ", "see sees seeing", "plan plans planned planning", "miss misses missed missing", "agree agrees", "match matches matched matching", "size sizes sized sizing", "watch watches",
        ] {
            let w = all(l);
            assert!(w.iter().all(|x| *x == w[0]), "{:?}", w);
        }
        // and these are not
        for l in ["string str", "thing th", "bus bu", "this thi", "speed spe", "bring br", "analysis analysi", "status statu", "open op", "need ne", "red r", "king k", "station state", "port portion", "process proces", "file fill", "add ad"] {
            let w = all(l);
            assert!(w[0] != w[1], "{:?}", w);
        }
    }
    #[test]
    fn names_give_their_parts() {
        assert_eq!(all("openFile"), ["openfile", "open", "fil"]);
        assert_eq!(all("max_size2 HTTPServer __init__ a_b"), ["maxsize2", "max", "size2", "httpserver", "http", "server", "init", "ab", "a", "b"]);
        assert_eq!(all("utf8, 1.234,50 don't"), ["utf8", "1", "234", "50", "don", "t"]);
        assert_eq!(all("東京都 x 大"), ["東京", "京都", "x", "大"]);
        let mut at = vec![];
        each("ä openFile", |_, i, p| at.push((i, p)));
        assert_eq!(at, [(0, false), (3, false), (3, true), (7, true)]);
        // whatever stands there, it ends and never cuts a letter in two
        for s in ["", "___", "_", "é_É_é", "ǅungla", "ß", "İstanbul_İ", "a_________b", &"aB".repeat(5000), "ﬁsh ⅷ ٣٤"] {
            each(s, |w, i, _| assert!(!w.is_empty() && s.is_char_boundary(i)));
        }
        assert_eq!(telling("Where is the port of the server set, and the ports?"), ["port", "server", "set"]);
    }
}
