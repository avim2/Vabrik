// XML and HTML, one step at a time, for the texts in documents (papers.rs). It keeps no tree, follows no address, and knows no
// words that a file defines for itself: "billion laughs" stay seven letters. Each letter is looked at once or twice, whatever
// a broken or hostile file holds.
pub enum Step<'a> {
    Open(Tag<'a>),
    /// the name of what ends here
    Close(&'a str),
    /// what stands between, as written: plain() makes it readable
    Text(&'a str),
    /// the same, to be taken as it is
    Raw(&'a str),
}
pub struct Tag<'a> {
    /// without the letters in front of the colon: "p" for w:p, a:p and text:p
    pub name: &'a str,
    rest: &'a str,
    pub empty: bool,
}
impl Tag<'_> {
    /// what stands behind a name such as "r:id" or "name"; "w:val" is also found with other letters in front
    pub fn get(&self, k: &str) -> Option<String> {
        let mut near = None;
        let mut r = self.rest;
        while let Some(e) = r.find('=') {
            let name = r[..e].trim().rsplit(char::is_whitespace).next().unwrap_or("");
            let v = r[e + 1..].trim_start();
            let Some(q) = v.chars().next().filter(|c| "\"'".contains(*c)) else {
                r = v;
                continue;
            };
            let Some(end) = v[1..].find(q) else { break };
            let value = &v[1..1 + end];
            if name == k {
                return Some(plain(value));
            }
            if near.is_none() && k.split_once(':').zip(name.split_once(':')).is_some_and(|(a, b)| a.1 == b.1) {
                near = Some(value);
            }
            r = &v[end + 2..];
        }
        near.map(plain)
    }
}
pub struct Steps<'a> {
    t: &'a str,
    /// a quotation mark was never closed: from here on a tag ends at the next >
    loose: bool,
}
pub fn steps(t: &str) -> Steps<'_> {
    Steps { t, loose: false }
}
fn local(n: &str) -> &str {
    n.rsplit(':').next().unwrap_or(n)
}
impl<'a> Steps<'a> {
    /// go on behind the next `s`, or to the end
    pub fn skip_to(&mut self, s: &str) {
        self.t = self.t.find(s).map(|i| &self.t[i + s.len()..]).unwrap_or("");
    }
    /// go on behind the next </name>, in small letters or in capitals
    pub fn skip_past(&mut self, name: &str) {
        let is = |i: usize| self.t.as_bytes().get(i + 2..i + 2 + name.len()).is_some_and(|n| n.eq_ignore_ascii_case(name.as_bytes()));
        self.t = self.t.match_indices("</").map(|x| x.0).find(|i| is(*i)).map(|i| &self.t[i + 2 + name.len()..]).unwrap_or("");
        self.skip_to(">");
    }
    fn end_of_tag(&mut self) -> Option<usize> {
        if !self.loose {
            let mut q = None;
            for (i, c) in self.t.bytes().enumerate() {
                match (q, c) {
                    (None, b'>') => return Some(i),
                    (None, b'"' | b'\'') => q = Some(c),
                    (Some(x), c) if x == c => q = None,
                    _ => {}
                }
            }
            self.loose = true;
        }
        self.t.find('>')
    }
}
impl<'a> Iterator for Steps<'a> {
    type Item = Step<'a>;
    fn next(&mut self) -> Option<Step<'a>> {
        loop {
            let t = self.t;
            if t.is_empty() {
                return None;
            }
            if !t.starts_with('<') {
                let n = t.find('<').unwrap_or(t.len());
                self.t = &t[n..];
                return Some(Step::Text(&t[..n]));
            }
            if t.starts_with("<!--") {
                self.skip_to("-->");
            } else if let Some(r) = t.strip_prefix("<![CDATA[") {
                let n = r.find("]]>").unwrap_or(r.len());
                self.t = r.get(n + 3..).unwrap_or("");
                return Some(Step::Raw(&r[..n]));
            } else if t.starts_with("<?") {
                self.skip_to("?>");
            } else if t.starts_with("<!") {
                // (what a file defines for itself stands in [ ])
                if t[..t.find('>').unwrap_or(t.len())].contains('[') {
                    self.skip_to("]");
                }
                self.skip_to(">");
            } else if let Some(r) = t.strip_prefix("</") {
                let n = r.find('>').unwrap_or(r.len());
                self.t = r.get(n + 1..).unwrap_or("");
                return Some(Step::Close(local(r[..n].trim())));
            } else if t[1..].starts_with(|c: char| c.is_alphabetic() || c == '_') {
                let Some(n) = self.end_of_tag() else {
                    self.t = "";
                    return None;
                };
                self.t = &t[n + 1..];
                let (inner, empty) = match t[1..n].strip_suffix('/') {
                    Some(i) => (i, true),
                    None => (&t[1..n], false),
                };
                let k = inner.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(inner.len());
                return Some(Step::Open(Tag { name: local(&inner[..k]), rest: &inner[k..], empty }));
            } else {
                // a < that begins nothing
                let n = t[1..].find('<').map(|i| i + 1).unwrap_or(t.len());
                self.t = &t[n..];
                return Some(Step::Text(&t[..n]));
            }
        }
    }
}

const SIGNS: [(&str, char); 107] = [
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", ' '), ("trade", '\u{2122}'), ("euro", '\u{20ac}'), ("bull", '\u{2022}'),
    ("hellip", '\u{2026}'), ("ndash", '\u{2013}'), ("mdash", '\u{2014}'), ("lsquo", '\u{2018}'), ("rsquo", '\u{2019}'), ("sbquo", '\u{201a}'), ("ldquo", '\u{201c}'),
    ("rdquo", '\u{201d}'), ("bdquo", '\u{201e}'), ("thinsp", '\u{2009}'), ("ensp", '\u{2002}'), ("emsp", '\u{2003}'), ("zwnj", '\u{200c}'), ("zwj", '\u{200d}'),
    ("lsaquo", '\u{2039}'), ("rsaquo", '\u{203a}'), ("dagger", '\u{2020}'), ("Dagger", '\u{2021}'), ("permil", '\u{2030}'), ("prime", '\u{2032}'), ("Prime", '\u{2033}'),
    ("oline", '\u{203e}'), ("frasl", '\u{2044}'), ("minus", '\u{2212}'), ("lowast", '\u{2217}'), ("radic", '\u{221a}'), ("infin", '\u{221e}'), ("asymp", '\u{2248}'),
    ("ne", '\u{2260}'), ("equiv", '\u{2261}'), ("le", '\u{2264}'), ("ge", '\u{2265}'), ("sum", '\u{2211}'), ("prod", '\u{220f}'), ("part", '\u{2202}'),
    ("int", '\u{222b}'), ("cap", '\u{2229}'), ("cup", '\u{222a}'), ("sub", '\u{2282}'), ("sup", '\u{2283}'), ("isin", '\u{2208}'), ("larr", '\u{2190}'),
    ("uarr", '\u{2191}'), ("rarr", '\u{2192}'), ("darr", '\u{2193}'), ("harr", '\u{2194}'), ("rArr", '\u{21d2}'), ("lArr", '\u{21d0}'), ("hArr", '\u{21d4}'),
    ("spades", '\u{2660}'), ("clubs", '\u{2663}'), ("hearts", '\u{2665}'), ("diams", '\u{2666}'), ("OElig", '\u{152}'), ("oelig", '\u{153}'), ("Scaron", '\u{160}'),
    ("scaron", '\u{161}'), ("Yuml", '\u{178}'), ("fnof", '\u{192}'), ("circ", '\u{2c6}'), ("tilde", '\u{2dc}'), ("Alpha", '\u{391}'), ("Beta", '\u{392}'),
    ("Gamma", '\u{393}'), ("Delta", '\u{394}'), ("Epsilon", '\u{395}'), ("Theta", '\u{398}'), ("Lambda", '\u{39b}'), ("Pi", '\u{3a0}'), ("Sigma", '\u{3a3}'),
    ("Phi", '\u{3a6}'), ("Psi", '\u{3a8}'), ("Omega", '\u{3a9}'), ("alpha", '\u{3b1}'), ("beta", '\u{3b2}'), ("gamma", '\u{3b3}'), ("delta", '\u{3b4}'),
    ("epsilon", '\u{3b5}'), ("zeta", '\u{3b6}'), ("eta", '\u{3b7}'), ("theta", '\u{3b8}'), ("iota", '\u{3b9}'), ("kappa", '\u{3ba}'), ("lambda", '\u{3bb}'),
    ("mu", '\u{3bc}'), ("nu", '\u{3bd}'), ("xi", '\u{3be}'), ("omicron", '\u{3bf}'), ("pi", '\u{3c0}'), ("rho", '\u{3c1}'), ("sigmaf", '\u{3c2}'), ("sigma", '\u{3c3}'),
    ("tau", '\u{3c4}'), ("upsilon", '\u{3c5}'), ("phi", '\u{3c6}'), ("chi", '\u{3c7}'), ("psi", '\u{3c8}'), ("omega", '\u{3c9}'),
];
/// the names of the letters and signs from 161 on, in their order
const LATIN: &str = "iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest \
    Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig \
    agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
/// a text as one reads it: &amp; and its like, and &#8364;. A name nobody knows stays as it is
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut r = s;
    while let Some(i) = r.find('&') {
        out.push_str(&r[..i]);
        r = &r[i..];
        // (the longest name has 8 letters)
        let known = r.as_bytes().iter().take(12).position(|b| *b == b';').and_then(|e| {
            let n = &r[1..e];
            let c = match n.strip_prefix('#') {
                Some(d) => d.strip_prefix(['x', 'X']).map(|h| u32::from_str_radix(h, 16)).unwrap_or_else(|| d.parse()).ok().and_then(char::from_u32).filter(|c| !c.is_control() || *c == '\n' || *c == '\t'),
                None => SIGNS.iter().find(|x| x.0 == n).map(|x| x.1).or_else(|| LATIN.split(' ').position(|x| x == n).and_then(|i| char::from_u32(0xa1 + i as u32))),
            };
            c.map(|c| (c, e + 1))
        });
        let (c, n) = known.unwrap_or(('&', 1));
        out.push(c);
        r = &r[n..];
    }
    out.push_str(r);
    out
}

/// words set small above the line or below it: a raised 6 behind 10 makes no 106, and the mark of a note is no part of the number
/// before it
#[derive(Default, Clone, Copy)]
pub struct Small {
    /// 1: above the line, -1: below it, 0: on it
    pub level: i8,
    was: i8,
}
impl Small {
    pub fn at(level: i8) -> Small {
        Small { level, was: 0 }
    }
    /// what has to stand between the words that are there and the next ones: "^", "_", " " or nothing
    pub fn sign(&mut self, there: &str, next: &str) -> &'static str {
        let was = std::mem::replace(&mut self.was, self.level);
        let (Some(a), Some(b)) = (there.chars().next_back(), next.chars().next()) else { return "" };
        if !(a.is_alphanumeric() || ")]".contains(a)) || !(b.is_alphanumeric() || "+-\u{2212}(".contains(b)) || was == self.level {
            return "";
        }
        let end = next.trim().to_lowercase();
        match self.level {
            // (1st, 2nd: nobody reads another number there)
            1 if ["st", "nd", "rd", "th", "er", "re", "e", "eme", "\u{e8}me", "o", "a", "tm", "sm"].contains(&end.as_str()) => "",
            1 => "^",
            -1 if a.is_ascii_digit() => "_",
            0 if b.is_ascii_digit() => " ",
            _ => "",
        }
    }
}
/// a piece of a formula that is more than one number or name stands in brackets
pub fn bracket(o: &mut String, from: usize) {
    let t = o[from..].trim();
    if t.chars().count() > 1 && t.chars().any(|c| !(c.is_alphanumeric() || ".,".contains(c))) {
        let t = format!("({})", t);
        o.truncate(from);
        o.push_str(&t);
    }
}

/// a table on a page: which columns are taken by cells that reach down from a row above, and the row that is being written
#[derive(Default)]
struct Table {
    down: Vec<u16>,
    /// where this row begins, the column that comes next, those written so far, how many cells it has
    row: Option<(usize, usize, usize, usize)>,
    /// a table stands in this row: it only puts things in their place, and its lines stay lines
    holds: bool,
}
const COLUMNS: usize = 1_000;
impl Table {
    fn cell(&mut self, out: &mut String, across: usize, down: u16) {
        let Some((_, col, written, cells)) = self.row.as_mut() else { return };
        while *col < COLUMNS && self.down.get(*col).is_some_and(|n| *n > 0) {
            self.down[*col] -= 1;
            *col += 1;
        }
        out.push_str(&"\t".repeat((*col).min(COLUMNS) - *written));
        *written = (*col).min(COLUMNS);
        *cells += 1;
        let to = (*col + across).min(COLUMNS);
        if down > 1 && self.down.len() < to {
            self.down.resize(to, 0);
        }
        for c in *col..to.min(self.down.len()) {
            self.down[c] = down - 1;
        }
        *col = to;
    }
    fn end_row(&mut self, out: &mut String) {
        let Some((from, col, _, cells)) = self.row.take() else { return };
        self.down.iter_mut().skip(col).for_each(|n| *n = n.saturating_sub(1));
        // (the paragraphs of a cell are one line, or its row would fall apart)
        if cells > 1 && !self.holds && out[from..].contains('\n') {
            let l = out[from..].split('\t').map(|c| c.split('\n').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\t");
            out.truncate(from);
            out.push_str(&l);
        }
        out.truncate(out.trim_end_matches(['\t', ' ']).len().max(from));
        self.holds = false;
    }
}

/// what one reads on a page written in HTML, at most papers::MOST of it
pub fn html(t: &str) -> String {
    let mut out = String::new();
    let mut it = steps(t);
    let mut pre = false;
    let mut small = Small::default();
    let mut tables: Vec<Table> = vec![];
    // inside a formula: each open piece, where its words begin, and how many pieces it has had
    let mut formula: Vec<(String, usize, usize)> = vec![];
    let line = |o: &mut String| if !o.is_empty() && !o.ends_with('\n') { o.push('\n') };
    while let Some(s) = it.next() {
        if out.len() > super::papers::MOST {
            break;
        }
        match s {
            Step::Text(x) => {
                let x = plain(x);
                if pre {
                    out.push_str(&x);
                } else {
                    for w in x.split_inclusive(char::is_whitespace) {
                        let k = w.trim_end();
                        if !k.is_empty() {
                            out.push_str(small.sign(&out, k));
                            out.push_str(k);
                        }
                        if k.len() < w.len() && !out.is_empty() && !out.ends_with([' ', '\n', '\t']) {
                            out.push(' ');
                        }
                    }
                }
            }
            Step::Raw(x) => out.push_str(x),
            Step::Open(g) => {
                let n = g.name.to_lowercase();
                let many = |k: &str, most: usize| g.get(k).or_else(|| g.get(&k.to_uppercase())).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, most);
                if n == "math" && !g.empty && formula.is_empty() {
                    formula.push((n, out.len(), 0));
                    continue;
                }
                if let Some((of, _, had)) = formula.last_mut() {
                    // (the same once more, for programs)
                    if n.starts_with("annotation") {
                        if !g.empty { it.skip_past(&n) }
                        continue;
                    }
                    let sign = match (of.as_str(), *had) {
                        ("mfrac", 1) => "/",
                        ("msup" | "mover", 1) | ("msubsup" | "munderover", 2) => "^",
                        ("msub" | "munder" | "msubsup" | "munderover", 1) => "_",
                        ("mroot", 1) => " root ",
                        _ => "",
                    };
                    *had += 1;
                    out.push_str(sign);
                    // (2 and a half: 2 1/2)
                    if n == "mfrac" && out.ends_with(|c: char| c.is_alphanumeric()) {
                        out.push(' ');
                    }
                    if n == "msqrt" {
                        out.push('\u{221a}');
                    }
                    if !g.empty && formula.len() < 1_000 {
                        formula.push((n, out.len(), 0));
                    }
                    continue;
                }
                match n.as_str() {
                    "script" | "style" if !g.empty => it.skip_past(&n),
                    "br" => out.push('\n'),
                    "sup" => small.level = 1,
                    "sub" => small.level = -1,
                    "li" => {
                        line(&mut out);
                        out.push_str("- ");
                    }
                    "td" | "th" => match tables.last_mut().filter(|t| t.row.is_some()) {
                        Some(t) => t.cell(&mut out, many("colspan", COLUMNS), many("rowspan", 60_000) as u16),
                        None if !out.is_empty() && !out.ends_with('\n') => out.push('\t'),
                        None => {}
                    },
                    "table" => {
                        if let Some(t) = tables.last_mut() { t.holds = true }
                        line(&mut out);
                        if !g.empty && tables.len() < 1_000 { tables.push(Table::default()) }
                    }
                    "tr" => {
                        if let Some(t) = tables.last_mut() { t.end_row(&mut out) }
                        line(&mut out);
                        if let Some(t) = tables.last_mut() { t.row = Some((out.len(), 0, 0, 0)) }
                    }
                    "pre" => pre = true,
                    "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "blockquote" | "section" | "article" | "hr" => line(&mut out),
                    _ => {}
                }
            }
            Step::Close(n) => {
                let n = n.to_lowercase();
                if let Some(i) = formula.iter().rposition(|f| f.0 == n) {
                    let from = formula[i].1.min(out.len());
                    formula.truncate(i);
                    match n.as_str() {
                        "mtd" => out.push(' '),
                        "mtr" => out.push_str("; "),
                        "msqrt" => {
                            let t = format!("({})", &out[from..]);
                            out.truncate(from);
                            out.push_str(&t);
                        }
                        _ if formula.last().is_some_and(|f| ["mfrac", "msup", "msub", "msubsup", "mroot", "mover", "munder", "munderover"].contains(&f.0.as_str())) => bracket(&mut out, from),
                        _ => {}
                    }
                    continue;
                }
                match n.as_str() {
                    "pre" => pre = false,
                    "sup" | "sub" => small.level = 0,
                    "tr" => {
                        if let Some(t) = tables.last_mut() { t.end_row(&mut out) }
                        line(&mut out);
                    }
                    "table" => {
                        if let Some(mut t) = tables.pop() { t.end_row(&mut out) }
                        line(&mut out);
                    }
                    "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "ul" | "ol" | "title" | "blockquote" => line(&mut out),
                    _ => {}
                }
            }
        }
    }
    tidy(&out)
}
/// no blanks at the end of a line and never two empty lines
pub fn tidy(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut none = 2;
    for l in t.lines() {
        let l = l.trim_end();
        none = if l.trim().is_empty() { none + 1 } else { 0 };
        if none < 2 {
            out.push_str(l);
            out.push('\n');
        }
    }
    out.truncate(out.trim_end().len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(t: &str) -> String {
        steps(t).filter_map(|s| match s { Step::Text(x) => Some(plain(x)), Step::Raw(x) => Some(x.into()), _ => None }).collect()
    }
    #[test]
    fn the_signs_have_their_names() {
        assert_eq!(LATIN.split(' ').count(), 95);
        assert_eq!(plain("&iexcl;&frac12;&Agrave;&times;&szlig;&yuml;&Scaron;&minus;&alpha;&nope;"), "\u{a1}\u{bd}\u{c0}\u{d7}\u{df}\u{ff}\u{160}\u{2212}\u{3b1}&nope;");
    }
    #[test]
    fn what_a_file_defines_for_itself_is_not_followed() {
        let t = "<?xml version=\"1.0\"?><!DOCTYPE l [<!ENTITY a \"ha\"><!ENTITY b \"&a;&a;&a;&a;\"><!ENTITY f SYSTEM \"file:///C:/Windows/win.ini\">]><l>&b; &f; &amp;&#8364;&#x41;</l>";
        assert_eq!(words(t), "&b; &f; &\u{20ac}A");
        assert_eq!(words("a<!-- <b>no</b> --><![CDATA[<x>&amp;]]> 1 < 2 <b a='>'>c</b>"), "a<x>&amp; 1 < 2 c");
        let g = steps("<w:sldId id=\"256\" r:id = 'rId&amp;2' x:val=\"7\"/>").next();
        assert!(matches!(&g, Some(Step::Open(g)) if g.empty && g.name == "sldId" && g.get("id").as_deref() == Some("256") && g.get("r:id").as_deref() == Some("rId&2") && g.get("w:val").as_deref() == Some("7") && g.get("no").is_none()));
    }
    #[test]
    fn a_page_as_one_reads_it() {
        assert_eq!(html("<html><head><title>T</title><style>p{}</style></head><body><p>One\n  <b>two</b> &eacute;</p><script>if (a<b) {}</script><ul><li>x</li><li>y</li></ul><table><tr><td>1</td><td>2</td></tr></table></body>"), "T\nOne two \u{e9}\n- x\n- y\n1\t2");
    }
    #[test]
    fn a_table_on_a_page_keeps_its_columns() {
        // an empty first cell, a cell over two columns, one that reaches down
        assert_eq!(html("<p>Costs</p><table><tr><th></th><th>2024</th><th>2025</th></tr><tr><td>Rent</td><td>5</td><td>6</td></tr><tr><td></td><td></td><td>7</td></tr></table>x"), "Costs\n\t2024\t2025\nRent\t5\t6\n\t\t7\nx");
        assert_eq!(html("<table><tr><td colspan=\"2\">Total</td><td>500</td></tr><TR><TD ROWSPAN=\"2\">A</TD><TD>1</TD><TD>2</TD></TR><tr><td>3</td><td>4</td></tr><tr><td>B<td>5</table>"), "Total\t\t500\nA\t1\t2\n\t3\t4\nB\t5");
        // the paragraphs of a cell stay in it; a table that only holds a letter keeps its lines
        assert_eq!(html("<table><tr><td><p>Lathe</p><p>old</p></td><td><p>5</p></td></tr></table>"), "Lathe old\t5");
        assert_eq!(html("<table><tr><td><p>Dear Ann,</p><p>pay 5.</p></td></tr><tr><td></td><td><table><tr><td>a</td><td>1</td></tr><tr><td>b</td><td>2</td></tr></table></td></tr></table>"), "Dear Ann,\npay 5.\n\na\t1\nb\t2");
    }
    #[test]
    fn small_digits_and_fractions_on_a_page() {
        assert_eq!(html("<p>10<sup>6</sup> cells, 1,200<sup>1</sup> people, 5 m<sup>2</sup>, H<sub>2</sub>O, C<sub>2</sub>H<sub>5</sub>, 1<sup>st</sup> May, 10<sub>2</sub>, x<sup>[3]</sup></p>"), "10^6 cells, 1,200^1 people, 5 m^2, H2O, C2H5, 1st May, 10_2, x[3]");
        assert_eq!(html("Take <math><mn>2</mn><mfrac><mn>1</mn><mn>2</mn></mfrac></math> or <math><semantics><msup><mi>x</mi><mrow><mi>n</mi><mo>+</mo><mn>1</mn></mrow></msup><annotation>x^{n+1}</annotation></semantics></math>, <math><msqrt><mn>9</mn></msqrt></math>"), "Take 2 1/2 or x^(n+1), \u{221a}(9)");
    }
    #[test]
    fn tags_in_capitals() {
        assert_eq!(html("<HTML><HEAD><STYLE>p{}</STYLE><Script>a</sCRIPT ></HEAD><BODY><P>Pay 500 euro.</P></BODY></HTML>"), "Pay 500 euro.");
    }
    #[test]
    fn a_broken_file_takes_no_time() {
        let t0 = std::time::Instant::now();
        for t in ["<a b=\"".repeat(300_000), "<".repeat(2_000_000), "<!--".repeat(500_000), "<![CDATA[".repeat(300_000), "&".repeat(2_000_000), "<!x[".repeat(500_000), "<a ".repeat(500_000), "<!a>".repeat(500_000)] {
            steps(&t).for_each(|s| if let Step::Text(x) = s { plain(x); });
        }
        for t in ["<style>".repeat(300_000), "<tr><td colspan=999>x<td>y".repeat(300_000), "<table>".repeat(300_000), "<math>".repeat(9) + &"<mfrac>".repeat(300_000), "<td rowspan=60000 colspan=1000>".repeat(100_000), format!("<table><tr>{}", "<td rowspan=60000 colspan=1000>x<tr>".repeat(100_000)), "<math><msqrt>".to_string() + &"x</msqrt><msqrt>".repeat(200_000)] {
            html(&t);
        }
        assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
    }
}
