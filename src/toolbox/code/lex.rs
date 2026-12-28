// Source text to words, for code_map: what is code, what is a comment, what is a string, in each language it reads. Names in the
// code inside a string (`${name}`, f"{name}") count as used, never as a place where something is defined (Tok::inner).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Rust,
    Python,
    Js,
    Ts,
    /// TypeScript with tags in it (.tsx); only at the door: parse() goes on with Ts
    Tsx,
    C,
    Cpp,
    Cs,
    Java,
    Kotlin,
    Go,
    Php,
    Ruby,
    Lua,
    Gd,
    Sql,
    Css,
    /// a page with scripts and styles in it
    Page,
}
use Lang::*;
impl Lang {
    /// by the end of a file's name
    pub fn of(end: &str) -> Option<Lang> {
        Some(match end {
            "rs" => Rust,
            "py" | "pyw" | "pyi" => Python,
            "js" | "mjs" | "cjs" | "jsx" => Js,
            "ts" | "mts" | "cts" => Ts,
            "tsx" => Tsx,
            "c" => C,
            // (a header can be either: read as C++, which knows more)
            "h" | "hpp" | "hh" | "hxx" | "cpp" | "cc" | "cxx" | "inl" | "ino" => Cpp,
            "cs" => Cs,
            "java" => Java,
            "kt" | "kts" => Kotlin,
            "go" => Go,
            "php" => Php,
            "rb" | "rake" => Ruby,
            "lua" => Lua,
            "gd" => Gd,
            "sql" => Sql,
            "css" | "scss" | "less" => Css,
            "html" | "htm" | "vue" | "svelte" => Page,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Rust => "Rust",
            Python => "Python",
            Js => "JavaScript",
            Ts | Tsx => "TypeScript",
            C => "C",
            Cpp => "C++",
            Cs => "C#",
            Java => "Java",
            Kotlin => "Kotlin",
            Go => "Go",
            Php => "PHP",
            Ruby => "Ruby",
            Lua => "Lua",
            Gd => "GDScript",
            Sql => "SQL",
            Css => "CSS",
            Page => "page with scripts",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum K {
    Id,
    Num,
    Str,
    /// one sign
    P,
    /// #if, #if 0, #else and #elif, #endif
    If,
    If0,
    Else,
    Fi,
}
#[derive(Clone, Copy, Debug)]
pub struct Tok {
    pub k: K,
    pub a: usize,
    pub b: usize,
    pub line: u32,
    /// the first on its line
    pub nl: bool,
    pub inner: bool,
}
#[derive(Default)]
pub struct Lexed {
    pub toks: Vec<Tok>,
    /// #define: the name, its line, the last line
    pub defines: Vec<(usize, usize, u32, u32)>,
    /// the line in which a string or comment begins that never ends
    pub open: Option<u32>,
}

struct Lex<'a> {
    s: &'a [u8],
    i: usize,
    line: u32,
    nl: bool,
    inner: u32,
    /// how many more times a < may turn out to be no tag (then none is looked for any more)
    tags: u32,
    /// how many tags are open
    deep: u32,
    /// how many words there were where the code in this string began
    begin: usize,
    l: Lang,
    o: Lexed,
    /// texts that begin on the next line (<<~END)
    later: Vec<(Vec<u8>, bool)>,
}
/// how a string ends
#[derive(Clone, Copy)]
struct How {
    /// \ takes the meaning from the next sign
    esc: bool,
    /// it may go over lines
    lines: bool,
    /// its own sign twice is that sign
    twice: bool,
    /// what begins code inside it
    code: &'static [u8],
}
const PLAIN: How = How { esc: true, lines: false, twice: false, code: b"" };
const LONG: How = How { lines: true, ..PLAIN };
const RAW: How = How { esc: false, ..LONG };

pub fn lex(s: &str, l: Lang) -> Lexed {
    let (l, tags) = if l == Tsx { (Ts, 50) } else { (l, if l == Js { 50 } else { 0 }) };
    let mut x = Lex { s: s.as_bytes(), i: 0, line: 1, nl: true, inner: 0, l, tags, deep: 0, begin: 0, o: Lexed::default(), later: vec![] };
    if x.s.starts_with(b"#!") && l != Rust {
        x.i = x.eol(0);
    }
    if l == Php {
        x.page();
    }
    x.code(x.s.len(), false);
    x.o
}
/// code in a string in code, and tags in tags: every one is a call in a call, and a made-up file can have a hundred thousand.
/// Only `code` and `tag` lead back to themselves; whoever calls them from inside them counts
const INNER_MOST: u32 = 30;
const TAGS_MOST: u32 = 60;
fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

impl Lex<'_> {
    fn at(&self, i: usize) -> u8 {
        self.s.get(i).copied().unwrap_or(0)
    }
    fn is(&self, w: &[u8]) -> bool {
        self.s[self.i.min(self.s.len())..].starts_with(w)
    }
    fn eol(&self, i: usize) -> usize {
        let i = i.min(self.s.len());
        self.s[i..].iter().position(|c| *c == b'\n').map_or(self.s.len(), |n| i + n)
    }
    fn find(&self, w: &[u8], from: usize) -> Option<usize> {
        let from = from.min(self.s.len());
        self.s[from..].windows(w.len()).position(|x| x == w).map(|n| from + n)
    }
    /// the end of a line that goes on when it ends with \
    fn long_line(&self, a: usize) -> usize {
        let mut j = self.eol(a);
        while j < self.s.len() && self.s[..j].strip_suffix(b"\r").unwrap_or(&self.s[..j]).ends_with(b"\\") {
            j = self.eol(j + 1);
        }
        j
    }
    /// go on to j, counting lines
    fn to(&mut self, j: usize) {
        let j = j.min(self.s.len()).max(self.i);
        self.line += self.s[self.i..j].iter().filter(|c| **c == b'\n').count() as u32;
        self.i = j;
    }
    fn never_ends(&mut self, line: u32) -> usize {
        self.o.open.get_or_insert(line);
        self.s.len()
    }
    fn push(&mut self, k: K, a: usize, b: usize) {
        let nl = std::mem::take(&mut self.nl);
        self.o.toks.push(Tok { k, a, b, line: self.line, nl, inner: self.inner > 0 });
    }
    /// can what stands before be a value (then / divides and % is a remainder)?
    fn value_before(&self) -> bool {
        const JS: [&[u8]; 14] = [b"return", b"typeof", b"case", b"in", b"of", b"delete", b"void", b"throw", b"new", b"else", b"do", b"instanceof", b"yield", b"await"];
        const RUBY: [&[u8]; 16] = [b"return", b"if", b"unless", b"while", b"until", b"and", b"or", b"not", b"when", b"in", b"then", b"do", b"else", b"elsif", b"puts", b"yield"];
        let Some(t) = self.o.toks.last().filter(|_| self.o.toks.len() > self.begin) else { return false };
        let w = &self.s[t.a..t.b];
        match t.k {
            K::Id => !(if self.l == Ruby { RUBY.contains(&w) } else { JS.contains(&w) }),
            K::Num | K::Str => true,
            K::P => matches!(w, b")" | b"]") || (w == b"}" && !self.nl),
            _ => false,
        }
    }
    /// `puts /x/` against `a / b`: a space before and none after
    fn spaced(&self) -> bool {
        self.o.toks.last().is_some_and(|t| t.k == K::Id && t.b < self.i) && !matches!(self.at(self.i + 1), b' ' | b'=' | b'\n')
    }

    /// everything up to `until`, or to the } that ends the code inside a string
    fn code(&mut self, until: usize, brace: bool) {
        let was = std::mem::replace(&mut self.begin, self.o.toks.len());
        self.code_inside(until, brace);
        self.begin = was;
    }
    fn code_inside(&mut self, until: usize, brace: bool) {
        let mut depth = 0u32;
        while self.i < until {
            let c = self.s[self.i];
            match c {
                b'\n' => {
                    self.line += 1;
                    self.i += 1;
                    self.nl = true;
                    self.later();
                    continue;
                }
                b' ' | b'\t' | b'\r' | 0x0c => {
                    self.i += 1;
                    continue;
                }
                // the line goes on
                b'\\' if self.at(self.i + 1) == b'\n' || (self.at(self.i + 1) == b'\r' && self.at(self.i + 2) == b'\n') => {
                    self.to(self.eol(self.i) + 1);
                    continue;
                }
                _ => {}
            }
            if self.comment() || self.heredoc() || self.string(until) || self.directive() || self.ident(until) {
                continue;
            }
            let a = self.i;
            if c.is_ascii_digit() {
                while word(self.at(self.i)) || (self.at(self.i) == b'.' && self.at(self.i + 1).is_ascii_digit()) || (self.at(self.i) == b'\'' && matches!(self.l, C | Cpp) && word(self.at(self.i + 1))) {
                    self.i += 1;
                }
                self.push(K::Num, a, self.i);
                continue;
            }
            match c {
                b'{' | b'(' | b'[' if brace => depth += 1,
                b'}' if brace && depth == 0 => return,
                b'}' | b')' | b']' if brace => depth = depth.saturating_sub(1),
                // f"{number:#x}", f"{name:>{width}}": how it is written is no code
                b':' if brace && depth == 0 && self.l == Python => {
                    while self.i < until && self.s[self.i] != b'}' {
                        self.line += (self.s[self.i] == b'\n') as u32;
                        self.i += 1;
                        if self.s[self.i - 1] == b'{' && self.inner < INNER_MOST {
                            self.inner += 1;
                            self.code(until, true);
                            self.inner -= 1;
                            self.i += (self.at(self.i) == b'}') as usize;
                        }
                    }
                    return;
                }
                _ => {}
            }
            self.push(K::P, a, a + 1);
            self.i += 1;
        }
    }

    fn comment(&mut self) -> bool {
        let (c, n, a) = (self.at(self.i), self.at(self.i + 1), self.i);
        let slashes = !matches!(self.l, Python | Gd | Ruby | Lua | Sql);
        let mut one_line = true;
        let j = if slashes && c == b'/' && n == b'/' {
            if matches!(self.l, C | Cpp) { self.long_line(a) } else { self.eol(a) }
        } else if (slashes || self.l == Sql) && c == b'/' && n == b'*' {
            one_line = false;
            let (mut j, mut deep) = (a + 2, 1);
            while j < self.s.len() && deep > 0 {
                if self.s[j..].starts_with(b"*/") {
                    deep -= 1;
                    j += 2;
                } else if matches!(self.l, Rust | Kotlin) && self.s[j..].starts_with(b"/*") {
                    deep += 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            if deep > 0 { self.never_ends(self.line) } else { j }
        } else if c == b'#' && (matches!(self.l, Python | Gd | Ruby) || (self.l == Php && n != b'[') || (self.l == Sql && (n == b' ' || (self.nl && !word(n))))) {
            self.eol(a)
        } else if c == b'-' && n == b'-' && self.l == Lua {
            self.long_bracket(a + 2).unwrap_or(self.eol(a))
        } else if c == b'-' && n == b'-' && self.l == Sql {
            self.eol(a)
        } else if self.l == Ruby && self.nl && self.is(b"=begin") {
            self.find(b"\n=end", a).map_or(self.s.len(), |j| self.eol(j + 1))
        } else if self.l == Ruby && self.nl && self.is(b"__END__") && matches!(self.at(a + 7), 0 | b'\r' | b'\n') {
            self.s.len()
        } else {
            return false;
        };
        // (in PHP the end of the code ends the comment)
        let j = if self.l == Php && one_line { self.s[a..j].windows(2).position(|x| x == b"?>").map_or(j, |n| a + n) } else { j };
        let was = self.line;
        self.to(j);
        self.nl |= self.line != was;
        true
    }
    /// Lua: [[ ]] and [==[ ]==]; the place after it
    fn long_bracket(&mut self, a: usize) -> Option<usize> {
        let n = self.s[(a + 1).min(self.s.len())..].iter().take_while(|c| **c == b'=').count();
        if self.at(a) != b'[' || self.at(a + 1 + n) != b'[' {
            return None;
        }
        let end = [b"]".to_vec(), vec![b'='; n], b"]".to_vec()].concat();
        Some(match self.find(&end, a + 2 + n) {
            Some(j) => j + end.len(),
            None => self.never_ends(self.line),
        })
    }

    /// a string that begins at `a`, whose opening is `q` at self.i, and whose end is `q`
    fn quoted(&mut self, a: usize, q: &[u8], how: How, until: usize) {
        let (at, tok, nl) = (self.line, self.o.toks.len(), self.nl);
        self.push(K::Str, a, a + 1);
        self.i += q.len();
        loop {
            if self.i >= until {
                if until == self.s.len() && how.lines {
                    self.never_ends(at);
                }
                break;
            }
            let c = self.s[self.i];
            if how.esc && c == b'\\' && self.l == Python && !how.code.is_empty() && self.at(self.i + 1) == b'{' {
                // (f"\\{{": a backslash and a bracket)
                self.i += 1;
            } else if how.esc && c == b'\\' {
                self.to(self.i + if self.at(self.i + 1) == b'\r' { 3 } else { 2 });
            } else if self.is(q) {
                self.i += q.len();
                if !(how.twice && self.is(q)) {
                    break;
                }
                self.i += q.len();
            } else if c == b'\n' && !how.lines {
                // an apostrophe in the words of a page (JSX) is no string
                if matches!(self.l, Js | Ts) {
                    self.o.toks.truncate(tok);
                    (self.i, self.line, self.nl) = (a, at, nl);
                    self.push(K::P, a, a + 1);
                    self.i += 1;
                    return;
                }
                break;
            } else if !how.code.is_empty() && self.is(how.code) && self.inner < INNER_MOST {
                self.i += how.code.len();
                if how.code == b"{" && self.at(self.i) == b'{' {
                    self.i += 1;
                    continue;
                }
                self.inner += 1;
                self.code(until, true);
                self.inner -= 1;
                self.i += (self.at(self.i) == b'}') as usize;
            } else if self.l == Kotlin && how.code == b"${" && c == b'$' && (self.at(self.i + 1).is_ascii_alphabetic() || self.at(self.i + 1) == b'_') {
                let b = self.i + 1;
                self.i = b;
                while word(self.at(self.i)) {
                    self.i += 1;
                }
                self.inner += 1;
                self.push(K::Id, b, self.i);
                self.inner -= 1;
            } else {
                self.line += (c == b'\n') as u32;
                self.i += 1;
            }
        }
        self.nl = false;
        self.i = self.i.min(self.s.len());
        self.o.toks[tok].b = self.i;
    }

    fn string(&mut self, until: usize) -> bool {
        let (c, a) = (self.s[self.i], self.i);
        let three = self.at(a + 1) == c && self.at(a + 2) == c;
        match (self.l, c) {
            (Rust, b'"') => self.quoted(a, b"\"", LONG, until),
            (Rust, b'\'') => {
                // a letter, or the name of a lifetime
                let n = self.at(a + 1);
                let len = match n {
                    0..=0x7f => 1,
                    0x80..=0xdf => 2,
                    0xe0..=0xef => 3,
                    _ => 4,
                };
                if n == b'\\' || self.at(a + 1 + len) == b'\'' {
                    self.quoted(a, b"'", PLAIN, until);
                } else {
                    self.push(K::P, a, a + 1);
                    self.i += 1;
                    while word(self.at(self.i)) {
                        self.i += 1;
                    }
                }
            }
            (Python | Gd, b'"' | b'\'') if three => self.quoted(a, &[c; 3], LONG, until),
            (Java, b'"') if three => self.quoted(a, b"\"\"\"", LONG, until),
            (Kotlin, b'"') if three => self.quoted(a, b"\"\"\"", How { code: b"${", ..RAW }, until),
            (Cs, b'"') if three => {
                let n = self.s[a..].iter().take_while(|c| **c == b'"').count();
                self.quoted(a, &vec![b'"'; n], RAW, until);
            }
            (Kotlin, b'"') => self.quoted(a, b"\"", How { code: b"${", ..PLAIN }, until),
            (Js | Ts, b'`') => self.quoted(a, b"`", How { code: b"${", ..LONG }, until),
            (Go, b'`') => self.quoted(a, b"`", RAW, until),
            (Ruby, b'"' | b'`') => self.quoted(a, &[c], How { code: b"#{", ..LONG }, until),
            (Ruby | Php | Gd, b'"' | b'\'') => self.quoted(a, &[c], LONG, until),
            (Sql, b'\'') => self.quoted(a, b"'", How { twice: true, ..RAW }, until),
            (Sql, b'"' | b'`' | b'[') => {
                // a name in quotes
                let q = if c == b'[' { b']' } else { c };
                match self.s[a + 1..].iter().take(300).take_while(|x| **x != b'\n').position(|x| *x == q) {
                    Some(n) if n > 0 && (c != b'[' || !self.s[a + 1].is_ascii_digit()) => {
                        self.push(K::Id, a + 1, a + 1 + n);
                        self.i = a + n + 2;
                    }
                    _ => return false,
                }
            }
            (Sql, b'$') => {
                // Postgres: $$ ... $$ and $body$ ... $body$
                let n = self.s[a + 1..].iter().take_while(|c| word(**c)).count();
                if self.at(a + 1 + n) != b'$' || self.at(a + 1).is_ascii_digit() {
                    return false;
                }
                let q = self.s[a..a + n + 2].to_vec();
                self.quoted(a, &q, RAW, until);
            }
            (Lua, b'[') => match self.long_bracket(a) {
                Some(j) => {
                    self.push(K::Str, a, j);
                    self.to(j);
                }
                None => return false,
            },
            (Cs, b'$' | b'@') => {
                let n = self.s[a..].iter().take(12).take_while(|c| matches!(**c, b'$' | b'@')).count();
                if self.at(a + n) != b'"' {
                    return false;
                }
                let (code, verbatim) = (self.s[a..a + n].contains(&b'$'), self.s[a..a + n].contains(&b'@'));
                self.i += n;
                let q = self.s[a + n..].iter().take_while(|c| **c == b'"').count();
                if q >= 3 && !verbatim {
                    self.quoted(a, &vec![b'"'; q], RAW, until);
                } else {
                    self.quoted(a, b"\"", How { esc: !verbatim, lines: verbatim, twice: verbatim, code: if code { b"{" } else { b"" } }, until);
                }
            }
            (Js | Ts, b'<') if self.tags > 0 && !self.value_before() && (self.at(a + 1).is_ascii_alphabetic() || self.at(a + 1) == b'>') => {
                let was = (self.i, self.line, self.nl, self.o.toks.len(), self.o.open);
                if !self.tag(until) {
                    (self.i, self.line, self.nl) = (was.0, was.1, was.2);
                    self.o.toks.truncate(was.3);
                    self.o.open = was.4;
                    self.tags = self.tags.saturating_sub(1);
                    return false;
                }
            }
            // (</div> is no pattern)
            (Js | Ts, b'/') => return !self.value_before() && !self.o.toks.last().is_some_and(|t| t.b == a && self.s[t.a] == b'<') && self.regex(until),
            (Ruby, b'/') => return (!self.value_before() || self.spaced()) && self.regex(until),
            (Ruby, b'%') if !self.value_before() || self.spaced() => {
                let mut j = a + 1 + self.at(a + 1).is_ascii_alphabetic() as usize;
                let o = self.at(j);
                if !o.is_ascii_punctuation() || o == b'=' {
                    return false;
                }
                let end = match o {
                    b'(' => b')',
                    b'[' => b']',
                    b'{' => b'}',
                    b'<' => b'>',
                    x => x,
                };
                let mut deep = 1;
                j += 1;
                while j < until && deep > 0 {
                    match self.s[j] {
                        b'\\' => j += 1,
                        x if x == end => deep -= 1,
                        x if x == o => deep += 1,
                        _ => {}
                    }
                    j += 1;
                }
                let j = j.min(until);
                self.push(K::Str, a, j);
                self.to(j);
            }
            (Ruby, b'?') if !self.value_before() && matches!(self.at(a + 1), b'"' | b'\'' | b'#' | b'/') && !word(self.at(a + 2)) => {
                self.push(K::Str, a, a + 2);
                self.i += 2;
            }
            (_, b'"' | b'\'') => self.quoted(a, &[c], PLAIN, until),
            _ => return false,
        }
        true
    }
    /// JSX: <a b="c" d={e}>words {code}</a>. Only what stands in {} is code; the name of a component counts as used
    fn tag(&mut self, until: usize) -> bool {
        self.deep += 1;
        let ok = self.deep < TAGS_MOST && self.tag_inside(until);
        self.deep -= 1;
        self.nl = false;
        ok
    }
    fn tag_inside(&mut self, until: usize) -> bool {
        let a = self.i;
        self.i += 1;
        while word(self.at(self.i)) || matches!(self.at(self.i), b'.' | b'-' | b':') {
            self.i += 1;
        }
        if self.at(a + 1).is_ascii_uppercase() {
            let mut b = a + 1;
            for part in self.s[a + 1..self.i].split(|c| matches!(c, b'.' | b'-' | b':')) {
                self.push(K::Id, b, b + part.len());
                b += part.len() + 1;
            }
        } else {
            self.push(K::Str, a, self.i.max(a + 2));
        }
        // what stands in the tag, then what stands after it
        let mut words = false;
        while self.i < until {
            let c = self.s[self.i];
            match c {
                b'\n' => {
                    self.line += 1;
                    self.i += 1;
                }
                b'{' => {
                    self.nl = false;
                    self.push(K::P, self.i, self.i + 1);
                    self.i += 1;
                    self.code(until, true);
                    if self.at(self.i) != b'}' {
                        return false;
                    }
                    self.nl = false;
                    self.push(K::P, self.i, self.i + 1);
                    self.i += 1;
                }
                b'<' if words && self.at(self.i + 1) == b'/' => {
                    let Some(e) = self.find(b">", self.i) else { return false };
                    self.to(e + 1);
                    return true;
                }
                b'<' => {
                    if !self.tag(until) {
                        return false;
                    }
                }
                _ if words => self.i += 1,
                b'>' => {
                    words = true;
                    self.i += 1;
                }
                b'/' if self.at(self.i + 1) == b'>' => {
                    self.i += 2;
                    return true;
                }
                b'/' if matches!(self.at(self.i + 1), b'/' | b'*') => drop(self.comment()),
                b'"' | b'\'' => {
                    let Some(e) = self.find(&[c], self.i + 1) else { return false };
                    self.to(e + 1);
                }
                _ if word(c) || matches!(c, b' ' | b'\t' | b'\r' | b'-' | b'.' | b':' | b'=') => self.i += 1,
                _ => return false,
            }
        }
        false
    }
    fn regex(&mut self, until: usize) -> bool {
        let (a, mut j, mut set) = (self.i, self.i + 1, false);
        while j < until {
            match self.s[j] {
                b'\\' => j += 1,
                b'\n' if self.l != Ruby => return false,
                b'[' => set = true,
                b']' => set = false,
                b'/' if !set => {
                    j += 1;
                    while self.at(j).is_ascii_alphabetic() {
                        j += 1;
                    }
                    self.push(K::Str, a, j);
                    self.to(j);
                    return true;
                }
                _ => {}
            }
            j += 1;
        }
        false
    }

    fn heredoc(&mut self) -> bool {
        let a = self.i;
        if self.l == Ruby && self.is(b"<<") {
            let loose = matches!(self.at(a + 2), b'~' | b'-');
            let q = self.at(a + 2 + loose as usize);
            let quote = matches!(q, b'"' | b'\'' | b'`');
            let b = a + 2 + loose as usize + quote as usize;
            let mut j = b;
            while word(self.at(j)) {
                j += 1;
            }
            if j == b || self.at(b).is_ascii_digit() || (quote && self.at(j) != q) || (!loose && ((!quote && !self.at(b).is_ascii_uppercase()) || (self.value_before() && !self.spaced()))) {
                return false;
            }
            self.later.push((self.s[b..j].to_vec(), loose));
            self.push(K::Str, a, j);
            self.i = j + quote as usize;
            return true;
        }
        if self.l == Php && self.is(b"<<<") {
            let b = a + 3 + self.s[a + 3..].iter().take_while(|c| matches!(**c, b' ' | b'\t' | b'"' | b'\'')).count();
            let id: Vec<u8> = self.s[b..].iter().copied().take_while(|c| word(*c)).collect();
            if id.is_empty() {
                return false;
            }
            let mut p = self.eol(b);
            let end = loop {
                if p >= self.s.len() {
                    break self.never_ends(self.line);
                }
                let l = p + 1 + self.s[p + 1..].iter().take_while(|c| matches!(**c, b' ' | b'\t')).count();
                if self.s[l..].starts_with(&id) && !word(self.at(l + id.len())) {
                    break l + id.len();
                }
                p = self.eol(p + 1);
            };
            self.push(K::Str, a, end);
            self.to(end);
            return true;
        }
        false
    }
    fn later(&mut self) {
        for (id, loose) in std::mem::take(&mut self.later) {
            let from = self.line;
            loop {
                if self.i >= self.s.len() {
                    self.never_ends(from);
                    break;
                }
                let e = self.eol(self.i);
                let l = self.s[self.i..e].strip_suffix(b"\r").unwrap_or(&self.s[self.i..e]);
                let end = if loose { l.trim_ascii_start() == id } else { l == id };
                self.to(e + 1);
                if end {
                    break;
                }
            }
        }
    }

    /// PHP: past the words of a page to the next code
    fn page(&mut self) {
        let j = self.find(b"<?", self.i).map_or(self.s.len(), |j| j + if self.s[j..].starts_with(b"<?php") { 5 } else if self.s[j..].starts_with(b"<?=") { 3 } else { 2 });
        self.to(j);
        self.nl = true;
    }

    /// lines that begin with # in C, C++ and C#, and the end of the code in PHP
    fn directive(&mut self) -> bool {
        if self.l == Php && self.is(b"?>") {
            self.push(K::P, self.i, self.i + 1);
            self.page();
            return true;
        }
        if self.at(self.i) != b'#' || !self.nl || !matches!(self.l, C | Cpp | Cs) || self.inner > 0 {
            return false;
        }
        let a = self.i;
        let end = if self.l == Cs { self.eol(a) } else { self.long_line(a) };
        let b = a + 1 + self.s[a + 1..].iter().take_while(|c| matches!(**c, b' ' | b'\t')).count();
        let what: Vec<u8> = self.s[b..].iter().copied().take_while(|c| word(*c)).collect();
        self.i = b + what.len();
        self.i += self.s[self.i..].iter().take_while(|c| matches!(**c, b' ' | b'\t')).count();
        let k = match &what[..] {
            b"if" if self.s[self.i.min(end)..end].trim_ascii() == b"0" => Some(K::If0),
            b"if" | b"ifdef" | b"ifndef" => Some(K::If),
            b"else" | b"elif" | b"elifdef" | b"elifndef" => Some(K::Else),
            b"endif" => Some(K::Fi),
            _ => None,
        };
        if let Some(k) = k {
            self.push(k, a, b + what.len());
        }
        let define = what == b"define" && self.l != Cs;
        if define {
            let n = self.i;
            while word(self.at(self.i)) {
                self.i += 1;
            }
            if self.i > n {
                let last = self.line + self.s[a..end].iter().filter(|c| **c == b'\n').count() as u32;
                self.o.defines.push((n, self.i, self.line, last));
            }
        }
        // (what stands in it is used, but nothing is defined by it)
        if k.is_some() || define {
            self.inner += 1;
            self.code(end, false);
            self.inner -= 1;
        }
        self.to(end);
        self.nl = true;
        true
    }

    fn ident(&mut self, until: usize) -> bool {
        let (c, a) = (self.s[self.i], self.i);
        let dollar = matches!(self.l, Js | Ts | Java);
        if self.l == Kotlin && c == b'`' {
            if let Some(n) = self.s[a + 1..].iter().take(300).take_while(|x| **x != b'\n').position(|x| *x == b'`') {
                self.push(K::Id, a + 1, a + 1 + n);
                self.i = a + n + 2;
                return true;
            }
        }
        let front = match self.l {
            Ruby if c == b'@' => 1 + (self.at(a + 1) == b'@') as usize,
            Cs if c == b'@' => 1,
            _ => 0,
        };
        let f = self.at(a + front);
        if !(f.is_ascii_alphabetic() || f == b'_' || f >= 0x80 || (dollar && f == b'$')) {
            return false;
        }
        let mut j = a + front + 1;
        while word(self.at(j)) || (self.at(j) == b'$' && (dollar || self.l == Sql)) {
            j += 1;
        }
        // strings that begin with letters
        let (w, q) = (&self.s[a..j], self.at(j));
        if matches!(q, b'"' | b'\'' | b'#') && w.len() <= 3 {
            match self.l {
                Python if q != b'#' && w.len() <= 2 && w.iter().all(|c| b"rRbBuUfFtT".contains(c)) => {
                    let code: &'static [u8] = if w.iter().any(|c| b"fFtT".contains(c)) { b"{" } else { b"" };
                    let three = self.at(j + 1) == q && self.at(j + 2) == q;
                    self.i = j;
                    self.quoted(a, &[q; 3][..if three { 3 } else { 1 }], How { code, lines: three, ..PLAIN }, until);
                    return true;
                }
                Rust if matches!(w, b"r" | b"br" | b"cr") && q != b'\'' => {
                    let n = self.s[j..].iter().take_while(|c| **c == b'#').count();
                    if self.at(j + n) == b'"' {
                        let end = [b"\"".to_vec(), vec![b'#'; n]].concat();
                        // (quoted() goes on by the length of the end: from here that is just past the opening)
                        self.i = j;
                        self.quoted(a, &end, RAW, until);
                        return true;
                    }
                    if w == b"r" && n == 1 && word(self.at(j + 1)) {
                        // r#type is the name "type"
                        let b = j + 1;
                        self.i = b;
                        while word(self.at(self.i)) {
                            self.i += 1;
                        }
                        self.push(K::Id, b, self.i);
                        return true;
                    }
                }
                Rust if matches!(w, b"b" | b"c") && q != b'#' => {
                    self.i = j;
                    self.quoted(a, &[q], LONG, until);
                    return true;
                }
                C | Cpp if q == b'"' && w.ends_with(b"R") => {
                    // R"x( ... )x"
                    if let Some(p) = self.s[j..].iter().take(20).position(|c| *c == b'(') {
                        let end = [b")", &self.s[j + 1..j + p], b"\""].concat();
                        let e = match self.find(&end, j + p) {
                            Some(e) => e + end.len(),
                            None => self.never_ends(self.line),
                        };
                        self.push(K::Str, a, e);
                        self.to(e);
                        return true;
                    }
                }
                _ => {}
            }
        }
        if self.l == Ruby && matches!(q, b'?' | b'!') && (self.at(j + 1) != b'=' || matches!(self.at(j + 2), b'=' | b'~' | b'>')) && !(q == b'?' && word(self.at(j + 1))) {
            j += 1;
        }
        self.push(K::Id, if self.l == Cs { a + front } else { a }, j);
        self.i = j;
        true
    }
}
