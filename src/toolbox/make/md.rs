// The Markdown a model writes, taken apart for make_file: what the text of a chat shows (ui\markdown.rs draws that), here as blocks and runs
// that a Word page or a slide is made from. What is not understood stays as the text it is; nothing is dropped without a word.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Al {
    Left,
    Middle,
    Right,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Head(usize, Vec<Run>),
    Text(Vec<Run>),
    /// how deep, its number (of a numbered list) and whether a new numbered list begins with it, a box to tick
    Item { depth: usize, number: Option<u32>, first: bool, tick: Option<bool>, runs: Vec<Run> },
    Quote(Vec<Block>),
    /// what stands behind the fence, and the text
    Code(String, String),
    /// the first row is the head
    Table(Vec<Al>, Vec<Vec<Vec<Run>>>),
    Picture { src: String, alt: String },
    Rule,
    Page,
}
/// the words of runs, without their looks. A new line in a run is '\n'
pub fn words(l: &[Run]) -> String {
    l.iter().map(|r| r.text.as_str()).collect()
}

// ---------------------------------------------------------------- runs
/// where the mark that opened just before `s` is closed; not in code, not after a blank, not behind a '\'
fn closes(s: &str, mark: &str) -> Option<usize> {
    let (b, m) = (s.as_bytes(), mark.as_bytes());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i] == b'`' {
            let n = b[i..].iter().take_while(|c| **c == b'`').count();
            let end = s[i + n..].find(&"`".repeat(n));
            i += n + end.map_or(0, |e| e + n);
            continue;
        }
        if b[i..].starts_with(m) {
            let n = b[i..].iter().take_while(|c| **c == m[0]).count();
            let blank = i == 0 || s[..i].ends_with(char::is_whitespace);
            // ("*" is not closed by a "**" that belongs to bold inside of it; "***" closes both)
            let fits = if m.len() == 1 { n != 2 } else { n >= 2 };
            let word = m[0] == b'_' && s[i + n..].starts_with(char::is_alphanumeric);
            if !blank && fits && !word {
                return Some(if m.len() == 1 || n == 2 { i } else { i + n - m.len() });
            }
            i += n;
            continue;
        }
        i += 1;
    }
    None
}
fn push(out: &mut Vec<Run>, look: &Run, text: &str) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(l) if (l.bold, l.italic, l.code, l.strike, &l.link) == (look.bold, look.italic, look.code, look.strike, &look.link) => l.text += text,
        _ => out.push(Run { text: text.into(), ..look.clone() }),
    }
}
/// may this address stand in a file? (one that runs a script or opens a file of the PC may not)
pub fn good_link(u: &str) -> bool {
    let l = u.trim().to_ascii_lowercase();
    l.starts_with("https://") || l.starts_with("http://") || l.starts_with("mailto:") || l.starts_with("tel:")
}
/// after so many [ that begin no link the rest are taken as they stand: each is looked at some way ahead
const OPEN: usize = 5_000;
fn inline(s: &str, look: &Run, out: &mut Vec<Run>, depth: usize) {
    let mut i = 0;
    let mut from = 0;
    // a mark that nothing closes from here on is not closed further on either: looked for once, or a long text of them takes minutes
    let mut never: Vec<&str> = vec![];
    let mut open = 0;
    let mut gt = 0;
    macro_rules! flush {
        () => {
            push(out, look, &s[from..i])
        };
    }
    while i < s.len() {
        let r = &s[i..];
        let c = r.chars().next().unwrap();
        let before = s[..i].chars().next_back();
        if c == '\\' && r[1..].starts_with(|c: char| c.is_ascii_punctuation()) {
            flush!();
            from = i + 1;
            i += 2;
            continue;
        }
        // (&euro; and &nbsp; as a page has them)
        if c == '&' && let Some(e) = r.bytes().take(12).position(|b| b == b';') {
            let sign = crate::toolbox::xml::plain(&r[..=e]);
            if sign != r[..=e] {
                flush!();
                push(out, look, &sign);
                i += e + 1;
                from = i;
                continue;
            }
        }
        if c == '`' {
            let n = r.bytes().take_while(|b| *b == b'`').count();
            let ticks = &r[..n];
            if let Some(e) = if never.contains(&ticks) { None } else { r[n..].find(ticks) } {
                flush!();
                push(out, &Run { code: true, ..look.clone() }, r[n..n + e].trim());
                i += n + e + n;
                from = i;
                continue;
            }
            never.push(ticks);
            i += n;
            continue;
        }
        if depth < 8 && matches!(c, '*' | '_' | '~') {
            let n = r.chars().take_while(|x| *x == c).count();
            let mark = match (c, n) {
                ('~', 2) => "~~",
                ('~', _) => "",
                ('*', 1) => "*",
                ('_', 1) => "_",
                ('*', _) => "**",
                _ => "__",
            };
            let inner = &r[mark.len().min(r.len())..];
            let opens = !mark.is_empty() && !never.contains(&mark) && inner.starts_with(|x: char| !x.is_whitespace()) && !(c == '_' && before.is_some_and(char::is_alphanumeric));
            if let Some(e) = if opens { closes(inner, mark) } else { None } {
                flush!();
                let mut l = look.clone();
                match mark {
                    "~~" => l.strike = true,
                    "*" | "_" => l.italic = true,
                    _ => l.bold = true,
                }
                inline(&inner[..e], &l, out, depth + 1);
                i += mark.len() + e + mark.len();
                from = i;
                continue;
            }
            if opens {
                never.push(mark);
            }
            i += n;
            continue;
        }
        let picture = r.starts_with("![");
        if (c == '[' || picture) && depth < 8 && open < OPEN {
            let at = if picture { 2 } else { 1 };
            let l = link(&r[at..]);
            open += l.is_none() as usize;
            if let Some((t, u, len)) = l {
                flush!();
                if picture {
                    // (one in the middle of a sentence: its words)
                    push(out, look, t);
                } else {
                    let l = if good_link(u) { Run { link: Some(u.trim().into()), ..look.clone() } } else { look.clone() };
                    inline(t, &l, out, depth + 1);
                }
                i += at + len;
                from = i;
                continue;
            }
        }
        if c == '<' {
            if let Some(b) = ["<br>", "<br/>", "<br />"].iter().find(|b| r.get(..b.len()).is_some_and(|x| x.eq_ignore_ascii_case(b))) {
                flush!();
                push(out, look, "\n");
                i += b.len();
                from = i;
                continue;
            }
            // (the next > is looked for once, not from every < on)
            if gt <= i {
                gt = s[i..].find('>').map_or(usize::MAX, |e| i + e);
            }
            if let Some(e) = Some(gt - i).filter(|_| gt < i + 2_000).filter(|e| good_link(&r[1..*e]) && !r[1..*e].contains(char::is_whitespace)) {
                flush!();
                push(out, &Run { link: Some(r[1..e].into()), ..look.clone() }, &r[1..e]);
                i += e + 1;
                from = i;
                continue;
            }
        }
        if c == 'h' && look.link.is_none() && (r.starts_with("https://") || r.starts_with("http://")) && !before.is_some_and(char::is_alphanumeric) {
            let e = r.find(|x: char| x.is_whitespace() || matches!(x, '<' | '>' | '"' | '|')).unwrap_or(r.len());
            let mut u = r[..e].trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_', '\'']);
            if u.ends_with(')') && !u.contains('(') {
                u = u.trim_end_matches(')');
            }
            if u.len() > 10 {
                flush!();
                push(out, &Run { link: Some(u.into()), ..look.clone() }, u);
                i += u.len();
                from = i;
                continue;
            }
        }
        i += c.len_utf8();
    }
    let i = s.len();
    push(out, look, &s[from.min(i)..i]);
}
/// "words](address "title") ..." -> the words, the address, how long it is
fn link(s: &str) -> Option<(&str, &str, usize)> {
    let (mut deep, mut e) = (0, None);
    let mut skip = false;
    // (no words of a link are longer than this)
    for (i, c) in s.char_indices().take(2_000) {
        match c {
            _ if skip => skip = false,
            '\\' => skip = true,
            '[' => deep += 1,
            ']' if deep == 0 => {
                e = Some(i);
                break;
            }
            ']' => deep -= 1,
            _ => {}
        }
    }
    let e = e?;
    let r = s[e + 1..].strip_prefix('(')?;
    let (mut deep, mut end) = (0, None);
    for (i, c) in r.char_indices().take(4_000) {
        match c {
            '(' => deep += 1,
            ')' if deep == 0 => {
                end = Some(i);
                break;
            }
            ')' => deep -= 1,
            _ => {}
        }
    }
    let end = end?;
    let u = r[..end].trim();
    let u = u.split_once(" \"").map_or(u, |x| x.0).trim().trim_start_matches('<').trim_end_matches('>');
    Some((&s[..e], u, e + 2 + end + 1))
}
/// the pictures in the middle of a line, a point or a cell: their words stay there, they themselves come right below
fn pictures(s: &str) -> Vec<Block> {
    let (mut out, mut i, mut open) = (vec![], 0, 0);
    while let Some(n) = s[i..].find(['!', '`', '\\']) {
        i += n;
        let r = &s[i..];
        if r.starts_with('\\') {
            i += 1 + r[1..].chars().next().map_or(0, char::len_utf8);
        } else if r.starts_with('`') {
            let n = r.bytes().take_while(|b| *b == b'`').count();
            // (what stands in code is no picture; a mark that nothing closes is only a mark)
            let e = if open < OPEN { r[n..].find(&r[..n]) } else { None };
            open += e.is_none() as usize;
            i += n + e.map_or(0, |e| e + n);
        } else if r.starts_with("![") && open < OPEN {
            let l = link(&r[2..]);
            open += l.is_none() as usize;
            i += l.map_or(2, |l| 2 + l.2);
            out.extend(l.map(|(alt, src, _)| Block::Picture { src: src.into(), alt: alt.into() }));
        } else {
            i += 1;
        }
    }
    out
}
/// what stands in a cell. A formula is taken as it is written: its * are no marks for slanted words (=B2*C2*D2), only what is around it is
fn cell(s: &str) -> Vec<Run> {
    for (m, look) in [("**", Run { bold: true, ..Run::default() }), ("__", Run { bold: true, ..Run::default() }), ("*", Run { italic: true, ..Run::default() }), ("`", Run { code: true, ..Run::default() }), ("", Run::default())] {
        let Some(f) = s.strip_prefix(m).and_then(|r| r.strip_suffix(m)).filter(|f| f.starts_with('=')) else { continue };
        // (a \ before a sign says that it is meant as it stands)
        let (mut t, mut c) = (String::new(), f.chars().peekable());
        while let Some(x) = c.next() {
            if x != '\\' || !c.peek().is_some_and(|n| matches!(n, '*' | '_' | '|' | '<' | '>' | '~' | '`' | '\\')) {
                t.push(x);
            } else {
                t.extend(c.next());
            }
        }
        return vec![Run { text: t, ..look }];
    }
    runs(s)
}
pub fn runs(s: &str) -> Vec<Run> {
    let mut l = vec![];
    inline(s, &Run::default(), &mut l, 0);
    l
}

// ---------------------------------------------------------------- blocks
fn indent(l: &str) -> usize {
    l.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}
/// "10. Mai", "3. Okt. 2026": a day and no third point of a list
fn dated(l: &str) -> bool {
    const MONTHS: [&str; 33] = [
        "januar", "j\u{e4}nner", "februar", "feber", "m\u{e4}rz", "april", "mai", "juni", "juli", "august", "september", "oktober", "november", "dezember", "jan", "feb", "m\u{e4}r", "apr", "jun", "jul", "aug", "sep", "sept", "okt", "nov",
        "dez", "marts", "maj", "december", "mars", "desember", "january", "february",
    ];
    let t = l.trim_start();
    let n = t.bytes().take_while(u8::is_ascii_digit).count();
    let Some(r) = t[n..].strip_prefix(". ").filter(|_| t[..n].parse().is_ok_and(|d: u32| (1..=31).contains(&d))) else { return false };
    let w: String = r.trim_start().chars().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
    MONTHS.contains(&w.as_str())
}
/// a plain text file, whose line ends count: a line is written on only where the next word had no room in it any more
pub fn typed(text: &str) -> String {
    let l: Vec<&str> = text.lines().map(str::trim_end).collect();
    let wide = l.iter().map(|l| l.chars().count()).max().unwrap_or(0).max(60);
    let mut o = String::with_capacity(text.len() + l.len() * 2);
    for (i, t) in l.iter().enumerate() {
        o += t;
        let next = l.get(i + 1).and_then(|n| n.split_whitespace().next());
        if !t.is_empty() && !t.starts_with('|') && next.is_some_and(|w| t.chars().count() + 1 + w.chars().count() <= wide) {
            o += "  ";
        }
        o.push('\n');
    }
    o
}
/// "- x", "* x", "+ x", "3. x", "3) x" -> its number, what comes after the mark, how wide the mark is
fn item(l: &str) -> Option<(Option<u32>, &str, usize)> {
    let t = l.trim_start();
    for m in ["- ", "* ", "+ ", "\u{2022} "] {
        if let Some(r) = t.strip_prefix(m) {
            return Some((None, r.trim(), 2));
        }
    }
    let n = t.bytes().take_while(u8::is_ascii_digit).count();
    let r = t.get(n..)?;
    let r = r.strip_prefix(". ").or(r.strip_prefix(") "))?;
    if (1..=9).contains(&n) && !dated(t) { Some((Some(t[..n].parse().ok()?), r.trim(), n + 2)) } else { None }
}
fn heading(l: &str) -> Option<(usize, &str)> {
    let t = l.trim();
    let n = t.bytes().take_while(|b| *b == b'#').count();
    let r = t.get(n..)?;
    ((1..=6).contains(&n) && r.starts_with([' ', '\t'])).then(|| (n, {
        // (# at its end close it only after a blank: "Intro to C#" keeps its own)
        let r = r.trim();
        let cut = r.trim_end_matches('#');
        if cut.is_empty() || cut.ends_with([' ', '\t']) { cut.trim_end() } else { r }
    }))
}
fn rule(l: &str) -> bool {
    let t: String = l.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && ["-", "*", "_"].iter().any(|m| t.chars().all(|c| m.starts_with(c)))
}
fn page(l: &str) -> bool {
    // (a longer line is none; this is asked for every line)
    let t = l.trim();
    if t.len() > 80 {
        return false;
    }
    let t = t.to_ascii_lowercase();
    let t = t.trim_start_matches("<!--").trim_end_matches("-->").trim().trim_start_matches('\\').replace([' ', '-', '_'], "");
    matches!(t.as_str(), "pagebreak" | "newpage")
}
fn cells(l: &str) -> Vec<String> {
    let t = l.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let (mut out, mut cur, mut back, mut code) = (vec![], String::new(), false, false);
    // (a mark for code that is never closed is a sign like any other: 6` | 12)
    let last = t.rfind('`');
    for (i, c) in t.char_indices() {
        if c == '|' && !code {
            if back {
                cur.pop();
                cur.push('|');
            } else {
                out.push(std::mem::take(&mut cur).trim().to_string());
            }
            back = false;
            continue;
        }
        code = if c == '`' && !back { !code && last != Some(i) } else { code };
        back = c == '\\' && !back;
        cur.push(c);
    }
    if !cur.trim().is_empty() || !t.ends_with('|') {
        out.push(cur.trim().to_string());
    }
    out
}
fn aligns(l: &str) -> Option<Vec<Al>> {
    if !l.contains('-') || !l.trim().chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t')) {
        return None;
    }
    let c = cells(l);
    c.iter().all(|c| c.trim_matches(':').len() >= 1 && c.trim_matches(':').bytes().all(|b| b == b'-')).then(|| {
        c.iter()
            .map(|c| match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => Al::Middle,
                (_, true) => Al::Right,
                _ => Al::Left,
            })
            .collect()
    })
}
fn picture(l: &str) -> Option<(String, String)> {
    let t = l.trim();
    let (alt, src, n) = link(t.strip_prefix("![")?)?;
    (n + 2 == t.len()).then(|| (src.to_string(), alt.to_string()))
}
/// is there nothing but pictures in this line?
fn only_pictures(s: &str) -> bool {
    let mut r = s.trim();
    while let Some((_, _, n)) = r.strip_prefix("![").and_then(link) {
        r = r[2 + n..].trim_start();
        r = r.strip_prefix("<br>").unwrap_or(r).trim_start();
    }
    r.is_empty()
}
/// the most cells of a table that is filled up to be even (how many a file takes is asked in make.rs)
const CELLS: usize = 1_000_000;
/// how many cells the tables of a text have, each as wide as its widest row
pub fn cells_of(l: &[Block]) -> usize {
    l.iter()
        .map(|b| match b {
            Block::Table(al, r) => al.len() * r.len(),
            Block::Quote(q) => cells_of(q),
            _ => 0,
        })
        .sum()
}
pub fn blocks(text: &str) -> Vec<Block> {
    let text = text.replace("\r\n", "\n");
    let mut l: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    // (the head of a file for site makers: not text)
    if l.first().is_some_and(|x| x.trim_end() == "---") {
        if let Some(e) = l.iter().skip(1).position(|x| x.trim_end() == "---").filter(|e| *e > 0 && l[1..=*e].iter().all(|x| x.contains(':') || x.starts_with([' ', '-']) || x.trim().is_empty())) {
            l.drain(..e + 2);
        }
    }
    read(&l, 0)
}
fn read(l: &[&str], deep: usize) -> Vec<Block> {
    let mut l = l.to_vec();
    let mut out: Vec<Block> = vec![];
    // how far each open list is moved in, is it numbered, its last number
    let mut lists: Vec<(usize, bool, u32)> = vec![];
    let (mut i, mut open_note) = (0, false);
    let mut para: Vec<&str> = vec![];
    fn close(para: &mut Vec<&str>, out: &mut Vec<Block>, listed: bool) {
        let Some(first) = para.first() else { return };
        // (moved in, below an open list: it goes on with its last point)
        let listed = listed && indent(first) > 0;
        let mut s = String::new();
        for (n, p) in para.iter().enumerate() {
            let hard = p.ends_with("  ") || p.ends_with('\\');
            s += p.trim().trim_end_matches('\\');
            if n + 1 < para.len() {
                s += if hard { "<br>" } else { " " };
            }
        }
        para.clear();
        let pics = pictures(&s);
        // (a line of pictures alone has no words)
        if !pics.is_empty() && only_pictures(&s) {
            out.extend(pics);
            return;
        }
        match (listed, out.last_mut()) {
            // a second line of a point belongs to it
            (true, Some(Block::Item { runs: r, .. })) => {
                let had = r.iter().any(|r| !r.text.is_empty());
                r.extend(runs(&format!("{}{}", if had { "<br>" } else { "" }, s)));
            }
            _ => out.push(Block::Text(runs(&s))),
        }
        out.extend(pics);
    }
    while i < l.len() {
        let (line, t) = (l[i], l[i].trim());
        if t.is_empty() {
            close(&mut para, &mut out, !lists.is_empty());
            i += 1;
            continue;
        }
        let ind = indent(line);
        // (```npm install``` in a line is a word of the text, not the beginning of a block)
        if let Some(f) = ["```", "~~~"].iter().find(|f| t.starts_with(**f)).filter(|f| **f == "~~~" || !t.trim_start_matches('`').contains('`')) {
            close(&mut para, &mut out, false);
            let n = t.bytes().take_while(|b| *b == f.as_bytes()[0]).count();
            let (lang, mut e) = (t[n..].trim().to_string(), i + 1);
            while e < l.len() && !(l[e].trim().len() >= n && l[e].trim().bytes().all(|b| b == f.as_bytes()[0])) {
                e += 1;
            }
            let code: Vec<&str> = l[i + 1..e.min(l.len())].iter().map(|c| c.get(ind.min(indent(c))..).unwrap_or(c)).collect();
            out.push(Block::Code(lang, code.join("\n")));
            i = e + 1;
            continue;
        }
        if page(line) {
            close(&mut para, &mut out, false);
            lists.clear();
            out.push(Block::Page);
            i += 1;
            continue;
        }
        // a note is left out, but not what stands behind it; one that never ends is no note
        if t.starts_with("<!--") && !open_note {
            if let Some((e, k)) = (i..l.len()).find_map(|e| l[e].find("-->").map(|k| (e, k))) {
                close(&mut para, &mut out, false);
                l[e] = &l[e][k + 3..];
                i = e;
                continue;
            }
            open_note = true;
        }
        if let Some((n, r)) = heading(line).filter(|_| ind < 4) {
            close(&mut para, &mut out, false);
            lists.clear();
            out.push(Block::Head(n, runs(r)));
            out.extend(pictures(r));
            i += 1;
            continue;
        }
        if rule(line) && (ind < 4) {
            close(&mut para, &mut out, false);
            lists.clear();
            out.push(Block::Rule);
            i += 1;
            continue;
        }
        if t.starts_with('>') && deep < 6 {
            close(&mut para, &mut out, false);
            let mut q = vec![];
            while i < l.len() && l[i].trim_start().starts_with('>') {
                let x = l[i].trim_start().trim_start_matches('>');
                q.push(x.strip_prefix(' ').unwrap_or(x));
                i += 1;
            }
            out.push(Block::Quote(read(&q, deep + 1)));
            continue;
        }
        if t.contains('|') && l.get(i + 1).is_some_and(|n| aligns(n).is_some_and(|a| a.len() == cells(line).len())) {
            close(&mut para, &mut out, false);
            let al = aligns(l[i + 1]).unwrap();
            let mut t = vec![cells(line)];
            i += 2;
            while i < l.len() && !l[i].trim().is_empty() && l[i].contains('|') {
                t.push(cells(l[i]));
                i += 1;
            }
            // (a row with more cells than the head has makes the table wider: nothing of it is lost)
            let mut al = al;
            let wide = t.iter().map(Vec::len).max().unwrap_or(0).min(al.len().max(60));
            al.resize(wide, Al::Left);
            let full = t.len() * wide <= CELLS;
            let mut pics = vec![];
            for r in &mut t {
                if r.len() > wide {
                    let more = r.split_off(wide).join(" | ");
                    r[wide - 1] += &format!(" | {more}");
                }
                if full {
                    r.resize(wide, String::new());
                }
                pics.extend(r.iter().filter(|c| c.contains("![")).flat_map(|c| pictures(c)));
            }
            out.push(Block::Table(al, t.iter().map(|r| r.iter().map(|c| cell(c)).collect()).collect()));
            out.extend(pics);
            continue;
        }
        // (a line of = under it makes a heading of a line)
        if para.len() == 1 && t.len() > 2 && t.bytes().all(|b| b == b'=') {
            lists.clear();
            out.push(Block::Head(1, runs(para.remove(0).trim())));
            i += 1;
            continue;
        }
        // (each day begins a line of its own)
        if dated(line) {
            close(&mut para, &mut out, !lists.is_empty());
        }
        if let Some((number, r, _)) = item(line) {
            close(&mut para, &mut out, !lists.is_empty());
            while lists.last().is_some_and(|x| x.0 > ind) {
                lists.pop();
            }
            // (two spaces are enough to go one deeper; one is a slip)
            let same = lists.last().is_some_and(|x| ind < x.0 + 2);
            let mut first = !same;
            if same {
                let x = lists.last_mut().unwrap();
                first = x.1 != number.is_some();
                x.1 = number.is_some();
            } else {
                lists.push((ind, number.is_some(), 0));
            }
            // (the first number counts, then it goes on by one, whatever stands there: "1. 1. 1." is 1, 2, 3)
            let x = lists.last_mut().unwrap();
            let number = number.map(|n| if first { n } else { x.2.saturating_add(1) });
            x.2 = number.unwrap_or(0);
            let tick = [("[ ] ", false), ("[x] ", true), ("[X] ", true)].iter().find_map(|(m, v)| r.strip_prefix(m).map(|r| (*v, r)));
            out.push(Block::Item { depth: lists.len() - 1, number, first, tick: tick.map(|t| t.0), runs: runs(tick.map_or(r, |t| t.1)) });
            let mut pics = pictures(r);
            i += 1;
            // the lines right below belong to the point
            while i < l.len() && !l[i].trim().is_empty() && indent(l[i]) > ind && item(l[i]).is_none() && !l[i].trim().starts_with("```") && !l[i].trim().starts_with("![") {
                para.push(l[i]);
                i += 1;
            }
            if !para.is_empty() {
                let s = para.drain(..).map(str::trim).collect::<Vec<_>>().join(" ");
                if let Some(Block::Item { runs: r, .. }) = out.last_mut() {
                    r.extend(runs(&format!(" {}", s)));
                }
                pics.extend(pictures(&s));
            }
            out.extend(pics);
            continue;
        }
        if let Some((src, alt)) = picture(line) {
            close(&mut para, &mut out, false);
            out.push(Block::Picture { src, alt });
            i += 1;
            continue;
        }
        if ind == 0 {
            lists.clear();
        }
        para.push(line);
        i += 1;
    }
    close(&mut para, &mut out, !lists.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn say(l: &[Run]) -> String {
        l.iter()
            .map(|r| {
                let mut s = r.text.replace('\n', "/");
                for (on, m) in [(r.code, "`"), (r.italic, "i"), (r.bold, "b"), (r.strike, "s")] {
                    if on {
                        s = format!("<{m}:{s}>");
                    }
                }
                r.link.as_ref().map(|u| format!("[{s}|{u}]")).unwrap_or(s)
            })
            .collect()
    }
    #[test]
    fn looks_of_words() {
        for (t, want) in [
            ("plain", "plain"),
            ("a **bold** and *slanted* and ***both***", "a <b:bold> and <i:slanted> and <b:<i:both>>"),
            ("**bold with *slanted* in it**", "<b:bold with ><b:<i:slanted>><b: in it>"),
            ("2 * 3 * 4 and a_b_c and snake_case_name", "2 * 3 * 4 and a_b_c and snake_case_name"),
            ("__init__ is _odd_", "<b:init> is <i:odd>"),
            ("`a * b` and ``x ` y``", "<`:a * b> and <`:x ` y>"),
            (r"\*not\* \[a\](b) C:\new", "*not* [a](b) C:\\new"),
            ("~~gone~~ ~5", "<s:gone> ~5"),
            ("see [the page](https://a.b/c_(d) \"t\").", "see [the page|https://a.b/c_(d)]."),
            ("[bad](javascript:alert(1)) [file](file:///c:/x)", "bad file"),
            ("at https://a.example/x_y_z, or <https://b.example>", "at [https://a.example/x_y_z|https://a.example/x_y_z], or [https://b.example|https://b.example]"),
            ("one<br>two", "one/two"),
            ("**not closed", "**not closed"),
            ("5 ** 2 ** 3", "5 ** 2 ** 3"),
            ("Größe **über** 日本 *語*", "Größe <b:über> 日本 <i:語>"),
        ] {
            assert_eq!(say(&runs(t)), want, "{t}");
        }
    }
    #[test]
    fn blocks_of_a_text() {
        let t = "---\ntitle: x\n---\n# One\nA line\nand more  \nnew line\n\n- a\n  still a\n- [x] b\n  1. in\n  2. in two\n- c\n\nText\n\n3. three\n4. four\n\n> quoted\n> more\n\n```rust\nfn x() {}\n\n  a\n```\n| A | B |\n|:--|--:|\n| 1 | x \\| y |\n| 2 |\n\n![A cat](cat.png)\n\n<!-- pagebreak -->\n***\nend";
        let b = blocks(t);
        let s: Vec<String> = b
            .iter()
            .map(|b| match b {
                Block::Head(n, r) => format!("h{n} {}", say(r)),
                Block::Text(r) => format!("t {}", say(r)),
                Block::Item { depth, number, first, tick, runs } => format!("i{depth}{}{}{} {}", number.map(|n| n.to_string()).unwrap_or("-".into()), if *first { "!" } else { "" }, tick.map_or("", |t| if t { "x" } else { "o" }), say(runs)),
                Block::Quote(q) => format!("q {q:?}").chars().take(9).collect(),
                Block::Code(l, c) => format!("c {l} {c:?}"),
                Block::Table(a, r) => format!("tab {a:?} {}", r.iter().map(|r| r.iter().map(|c| say(c)).collect::<Vec<_>>().join(";")).collect::<Vec<_>>().join("/")),
                Block::Picture { src, alt } => format!("p {src} {alt}"),
                Block::Rule => "rule".into(),
                Block::Page => "page".into(),
            })
            .collect();
        let want = ["h1 One", "t A line and more/new line", "i0-! a still a", "i0-x b", "i11! in", "i12 in two", "i0- c", "t Text", "i03! three", "i04 four", "q [Text([", "c rust \"fn x() {}\\n\\n  a\"", "tab [Left, Right] A;B/1;x | y/2;", "p cat.png A cat", "page", "rule", "t end"];
        assert_eq!(s.iter().map(|s| s.as_str()).collect::<Vec<_>>().iter().map(|s| s.chars().take(60).collect::<String>()).collect::<Vec<_>>(), want.iter().map(|s| s.chars().take(60).collect::<String>()).collect::<Vec<_>>());
    }
    #[test]
    fn nothing_breaks_it() {
        // every cut of a hard text, and long runs of marks, end soon and do not panic
        let t = "# a\n- **b\n  - `c\n|x|y|\n|-|-|\n|1|\n> q\n>> r\n```\n![a](b\n[é](ü) *ö* __ü__ \\";
        for i in (0..=t.len()).filter(|i| t.is_char_boundary(*i)) {
            blocks(&t[..i]);
            blocks(&t[i..]);
        }
        let began = std::time::Instant::now();
        // (each about as long as the largest file that is taken, in a tenth of it)
        for m in ["*", "_", "`", "[", "![", ">", "- ", "**a ", "|", "~", "\\", "<br>", "([", "<", "<a", "![a](", "[a](", "[a](b", "<!--\n", "<!-- a\n\n", "1. a\n", "- a\n\n  b\n\n", "  b\n\n", "a ``b` ", "![a](b) ", "|a|b|\n|-|-|\n|1|\n\n", "```\n", "> > a\n", "# a\n", "*a _b ", "https://a.bc/d "] {
            let t0 = std::time::Instant::now();
            blocks(&format!("- x\n\n{}", m.repeat(400_000 / m.len())));
            assert!(t0.elapsed().as_secs() < 8, "{m:?} {:?}", t0.elapsed());
        }
        assert!(began.elapsed().as_secs() < 60, "{:?}", began.elapsed());
    }
    /// how a text looks that nobody wrote as Markdown
    #[test]
    fn simple_texts_keep_their_shape() {
        let s = |t: &str| blocks(t).iter().map(|b| match b {
            Block::Head(n, r) => format!("h{n} {}", say(r)),
            Block::Text(r) => format!("t {}", say(r)),
            Block::Item { number, runs, .. } => format!("i{} {}", number.unwrap_or(0), say(runs)),
            _ => "?".into(),
        }).collect::<Vec<_>>().join("|");
        assert_eq!(s(&typed("Ann Example\nLong Street 5\n12345 Town\n\nDear Ann")), "t Ann Example/Long Street 5/12345 Town|t Dear Ann");
        // (a line that was full goes on in the next one)
        let full = "This line of a letter was written until there was no more room in it";
        assert_eq!(s(&typed(&format!("{full}\nand goes on here\nBye"))), format!("t {full} and goes on here/Bye"));
        assert_eq!(s("10. Mai Doctor\n12. Mai Dentist\n3. Juni Party\n\n1. a\n5. b"), "t 10. Mai Doctor|t 12. Mai Dentist|t 3. Juni Party|i1 a|i2 b");
        assert_eq!(s("Title\n=====\n5&nbsp;&euro; and &nothing; `&euro;` == x"), "h1 Title|t 5 \u{20ac} and &nothing; <`:&euro;> == x");
    }
    /// what stands in the text stands in the file: no word and no picture is dropped
    #[test]
    fn nothing_is_lost() {
        let s = |t: &str| format!("{:?}", blocks(t)).replace("bold: false, italic: false, code: false, strike: false, link: None", "");
        assert!(s("## Intro to C#").contains("Intro to C#") && s("## Closed ##").contains("\"Closed\"") && s("# #").contains("Head(1, [])"));
        assert!(s("<!-- note --> Total due: 500").contains("Total due: 500") && !s("<!-- note\nmore --> Total\nnext").contains("more") && s("<!-- note\nmore -->\n# Total").contains("Head(1"));
        assert!(s("<!-- open\n\nTotal due: 500\n\n<!-- b").contains("Total due: 500"));
        // a row with more cells than the head
        let Block::Table(al, r) = &blocks("|a|b|\n|-|-|\n|1|2|3|\n|4|")[0] else { panic!() };
        assert!(al.len() == 3 && r.iter().all(|r| r.len() == 3) && words(&r[1][2]) == "3");
        let l = blocks("```npm install``` puts it there.\n\nNext.");
        assert!(l.len() == 2 && matches!(&l[0], Block::Text(r) if words(r) == "npm install puts it there."), "{l:?}");
        // (one mark for code alone in a row is a sign of the text; two still hold a | together)
        let Block::Table(_, r) = &blocks("|a|b|\n|-|-|\n|Pipe 6`|12|\n|`x|y`|3|")[0] else { panic!() };
        assert_eq!(r[1..].iter().map(|r| r.iter().map(|c| words(c)).collect::<Vec<_>>().join(";")).collect::<Vec<_>>(), ["Pipe 6`;12", "x|y;3"]);
        let Block::Table(al, r) = &blocks(&format!("|a|\n|-|\n|{}", "x|".repeat(100)))[0] else { panic!() };
        assert!(al.len() == 60 && words(&r[1][59]).matches('x').count() == 41);
        // formulas are no Markdown
        let Block::Table(_, r) = &blocks("|a|\n|-|\n|=B2*12*2|\n|**=B2*C2*D2**|\n|=COUNTIF(A2:A9,\"*x*\")|\n|=B2\\*C2|\n|`=A1_b_`|\n|*b* and = 3|")[0] else { panic!() };
        let l: Vec<String> = r.iter().map(|r| words(&r[0])).collect();
        assert_eq!(l, ["a", "=B2*12*2", "=B2*C2*D2", "=COUNTIF(A2:A9,\"*x*\")", "=B2*C2", "=A1_b_", "b and = 3"]);
        assert!(r[2][0][0].bold && !r[1][0][0].bold);
        // pictures wherever they stand
        for (t, n, words) in [("![a](a.png) ![b](b.png)", 2, ""), ("![a](a.png)\n![b](b.png)", 2, ""), ("Press ![gear](g.png) now", 1, "Press gear now"), ("- one ![x](x.png)\n- two", 1, "two"), ("|a|\n|-|\n|![x](x.png)|", 1, "x"), ("# T ![x](x.png)", 1, "T x"), ("`![x](x.png)`", 0, "![x](x.png)"), ("\\![x](x.png)", 0, "!x"), ("[![x](x.png)](https://a.bc)", 1, "x")] {
            let b = blocks(t);
            let got = b.iter().filter(|b| matches!(b, Block::Picture { .. })).count();
            assert!(got == n && s(t).contains(words), "{t}: {b:?}");
        }
        // 1. 1. 1. is 1, 2, 3, also after a deeper list
        let l: Vec<u32> = blocks("1. a\n1. b\n   1. x\n   1. y\n1. c\n\ntext\n\n5. d\n9. e").iter().filter_map(|b| if let Block::Item { number, .. } = b { *number } else { None }).collect();
        assert_eq!(l, [1, 2, 1, 2, 3, 5, 6]);
    }
}
