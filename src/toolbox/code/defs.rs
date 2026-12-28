// What a source file defines, for code_map: from its words (lex.rs), language by language. Every definition has its first and last
// line and the one it stands in. A frame is one pair of brackets that is being looked through; frames wait in a list, not on the
// stack, so that a file of a million brackets cannot end the program.
use super::lex::{lex, Lang, Tok, K};
use Lang::*;

#[derive(Clone, Debug)]
pub struct Def {
    pub kind: &'static str,
    pub name: String,
    /// written before the name: Foo in Foo::bar, func (f *Foo) bar, Foo.prototype.bar
    pub owner: String,
    pub line: u32,
    pub end: u32,
    /// where the name stands
    pub at: (usize, usize),
    /// where its first line of code stands
    pub head: (usize, usize),
    /// the definition it stands in
    pub up: Option<usize>,
}
pub struct Parsed {
    pub lang: Lang,
    pub defs: Vec<Def>,
    pub toks: Vec<Tok>,
    /// what could not be read, in plain words
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ctx {
    Block,
    Class,
    Object,
    Other,
}
#[derive(Clone, Copy, Debug)]
struct F {
    i: usize,
    end: usize,
    ctx: Ctx,
    up: Option<usize>,
    /// JS: functions in this object are part of what is defined at the top
    named: bool,
    /// nothing but the file, a module or a namespace around it
    top: bool,
    /// JS: after a comma the next name of `let a = 1, b = 2`
    more: bool,
}
struct P<'a> {
    s: &'a str,
    l: Lang,
    t: Vec<Tok>,
    /// the other end of a bracket (itself: it has none)
    pair: Vec<usize>,
    d: Vec<Def>,
    /// what is to be looked through next, inside of what was just found
    nest: Option<F>,
    /// steps taken, and how many there may be: a file made to be slow ends early, and it is said (after())
    steps: std::cell::Cell<u64>,
    most: u64,
}

pub fn parse(s: &str, l: Lang) -> Parsed {
    if l == Page {
        return page(s);
    }
    if l == Css {
        return Parsed { lang: l, defs: css(s), toks: vec![], notes: vec![] };
    }
    let lx = lex(s, l);
    let l = if l == Tsx { Ts } else { l };
    let mut notes = vec![];
    let (t, skipped) = branches(&lx.toks, s);
    let (pair, lost) = pairs(&t, s);
    let most = 60 * t.len() as u64 + 100_000;
    let mut p = P { s, l, t, pair, d: vec![], nest: None, steps: Default::default(), most };
    match l {
        Python | Gd => p.by_indent(),
        Ruby => p.ruby(),
        Lua => p.lua(),
        Sql => p.sql(),
        _ => p.frames(),
    }
    for (a, b, line, end) in &lx.defines {
        let head = (s[..*a].rfind('#').unwrap_or(*a), s[*b..].find(['\n', '\\']).map_or(s.len(), |n| b + n));
        p.d.push(Def { kind: "macro", name: s[*a..*b].into(), owner: String::new(), line: *line, end: *end, at: (*a, *b), head, up: None });
    }
    if !lx.defines.is_empty() {
        p.by_place();
    }
    if p.steps.get() > most {
        notes.push("It is too tangled to be read to its end: definitions are missing.".into());
    }
    if let Some(n) = lx.open {
        notes.push(format!("A string or comment that begins in line {} never ends, so what comes after it was not read.", n));
    }
    if let Some(n) = lost {
        notes.push(format!("The brackets do not match up from about line {} on, so the ends of definitions there can be wrong.", n));
    }
    if skipped > 0 {
        notes.push(format!("{} lines in other branches of #if were not looked at for definitions.", skipped));
    }
    Parsed { lang: l, defs: p.d, toks: lx.toks, notes }
}

/// the words that are code of this file (not code inside strings), with one branch of each #if when its brackets are open
fn branches(all: &[Tok], s: &str) -> (Vec<Tok>, u32) {
    let mut out: Vec<Tok> = Vec::with_capacity(all.len());
    // for each open #if: where its branches begin, is the first one #if 0
    let mut open: Vec<(Vec<usize>, bool)> = vec![];
    // (many in one another are counted again and again: at some point no more)
    let (mut skipped, mut work) = (0, 0);
    for t in all.iter().filter(|t| !t.inner) {
        match t.k {
            K::If | K::If0 => open.push((vec![out.len()], t.k == K::If0)),
            K::Else => {
                if let Some(o) = open.last_mut() {
                    o.0.push(out.len());
                }
            }
            K::Fi => {
                let Some((mut l, dead)) = open.pop() else { continue };
                l.push(out.len());
                let balance = |a: usize, b: usize| out[a..b].iter().map(|t| match &s[t.a..t.b] { "{" | "(" | "[" => 1, "}" | ")" | "]" => -1, _ => 0 }).sum::<i32>();
                work += out.len() - l[0];
                let whole = work > 30 * all.len() + 100_000 || l.windows(2).all(|w| balance(w[0], w[1]) == 0);
                let keep = (dead && l.len() > 2) as usize;
                for i in (0..l.len() - 1).rev() {
                    let never = dead && i == 0;
                    if !never && (whole || i == keep) {
                        continue;
                    }
                    if !never && l[i] < l[i + 1] {
                        skipped += out[l[i + 1] - 1].line - out[l[i]].line + 1;
                    }
                    out.drain(l[i]..l[i + 1]);
                }
            }
            _ => out.push(*t),
        }
    }
    (out, skipped)
}
/// which brackets belong together, and the line where they first do not
fn pairs(t: &[Tok], s: &str) -> (Vec<usize>, Option<u32>) {
    let mut pair: Vec<usize> = (0..t.len()).collect();
    let mut open: Vec<(usize, u8)> = vec![];
    let mut lost = None;
    for (i, x) in t.iter().enumerate().filter(|(_, x)| x.k == K::P) {
        let c = s.as_bytes()[x.a];
        match c {
            b'(' => open.push((i, b')')),
            b'[' => open.push((i, b']')),
            b'{' => open.push((i, b'}')),
            // (one that was never closed is given up when what is around it closes)
            b')' | b']' | b'}' => match open.iter().rev().take(50).position(|o| o.1 == c) {
                Some(n) => {
                    if n > 0 {
                        lost.get_or_insert(t[open[open.len() - n].0].line);
                    }
                    open.truncate(open.len() - n);
                    if let Some((o, _)) = open.pop() {
                        (pair[o], pair[i]) = (i, o);
                    }
                }
                None => drop(lost.get_or_insert(x.line)),
            },
            _ => {}
        }
    }
    if let Some((o, _)) = open.first() {
        lost.get_or_insert(t[*o].line);
    }
    (pair, lost)
}

fn is(w: &str, l: &[&str]) -> bool {
    l.contains(&w)
}
/// a word of the file as one of ours
fn kind_of(w: &str, l: &[&'static str]) -> &'static str {
    l.iter().find(|x| **x == w).copied().unwrap_or("")
}

impl P<'_> {
    /// the text of a word ("" past the end)
    fn w(&self, i: usize) -> &str {
        self.t.get(i).and_then(|t| self.s.get(t.a..t.b)).unwrap_or("")
    }
    fn prev(&self, i: usize) -> &str {
        if i == 0 { "" } else { self.w(i - 1) }
    }
    fn id(&self, i: usize) -> bool {
        self.t.get(i).is_some_and(|t| t.k == K::Id)
    }
    /// a word that is a name though it looks like one of the language: r#type, `class`
    fn quoted(&self, i: usize) -> bool {
        matches!(self.l, Rust | Kotlin) && self.t.get(i).is_some_and(|t| t.a > 0 && matches!(self.s.as_bytes()[t.a - 1], b'#' | b'`'))
    }
    fn nl(&self, i: usize) -> bool {
        self.t.get(i).is_none_or(|t| t.nl)
    }
    /// no space between this word and the next
    fn adj(&self, i: usize) -> bool {
        i + 1 < self.t.len() && self.t[i].b == self.t[i + 1].a
    }
    /// two signs that are one: "::", "=>", "->"
    fn two(&self, i: usize, w: &str) -> bool {
        self.adj(i) && self.w(i) == &w[..1] && self.w(i + 1) == &w[1..]
    }
    /// do the two signs before i make this one?
    fn two_before(&self, i: usize, w: &str) -> bool {
        i > 1 && self.two(i - 2, w)
    }
    fn opener(&self, i: usize) -> bool {
        matches!(self.w(i), "(" | "[" | "{")
    }
    /// the word after this one, or after the brackets it opens
    fn after(&self, i: usize, end: usize) -> usize {
        self.steps.set(self.steps.get() + 1);
        if self.steps.get() > self.most {
            end.max(i + 1)
        } else if !self.opener(i) {
            i + 1
        } else if self.pair[i] > i {
            self.pair[i] + 1
        } else if self.w(i) == "{" && !matches!(self.l, Python | Gd | Ruby | Lua | Sql) {
            end.max(i + 1)
        } else {
            // (one that never ends: go on behind it, or everything after it is lost)
            i + 1
        }
    }
    /// where the brackets that open at i end
    fn close(&self, i: usize, end: usize) -> usize {
        self.after(i, end) - 1
    }
    /// past <...> of a type; the same place when it is no such thing
    fn angle(&self, i: usize, end: usize) -> usize {
        if self.w(i) != "<" {
            return i;
        }
        let (mut d, mut j) = (0, i);
        while j < end.min(i + 800) {
            match self.w(j) {
                "<" => d += 1,
                ">" if !(self.t[j - 1].b == self.t[j].a && is(self.w(j - 1), &["-", "="])) => {
                    d -= 1;
                    if d == 0 {
                        self.steps.set(self.steps.get() + (j - i) as u64);
                        return j + 1;
                    }
                }
                "(" | "[" | "{" => {
                    j = self.after(j, end);
                    continue;
                }
                ")" | "]" | "}" | ";" => break,
                _ => {}
            }
            j += 1;
        }
        self.steps.set(self.steps.get() + (j - i) as u64);
        i
    }
    /// past <...>, or past the word or bracket
    fn over(&self, i: usize, end: usize) -> usize {
        let k = self.angle(i, end);
        if k > i { k } else { self.after(i, end) }
    }
    /// back over <...>: where it begins
    fn angle_back(&self, i: usize) -> usize {
        let (mut d, mut j) = (0, i);
        while j > 0 && i - j < 400 {
            match self.w(j) {
                ">" => d += 1,
                "<" => {
                    d -= 1;
                    if d == 0 {
                        return j;
                    }
                }
                ";" | "{" | "}" => return i,
                _ => {}
            }
            j -= 1;
        }
        i
    }
    /// the last line of a word (a string can have many)
    fn last_line(&self, i: usize) -> u32 {
        self.t.get(i.min(self.t.len().saturating_sub(1))).map_or(0, |t| t.line + self.s.as_bytes()[t.a..t.b].iter().filter(|c| **c == b'\n').count() as u32)
    }
    /// a definition: `name` its name, `from` its first word, `to` the word after its first line of code, `last` its last word
    fn add(&mut self, kind: &'static str, name: usize, from: usize, to: usize, last: usize, up: Option<usize>) -> usize {
        let name = name.min(self.t.len() - 1);
        let n = self.t[name];
        let text = self.w(name).trim_matches(['"', '\'']).to_string();
        let to = to.clamp(name + 1, self.t.len());
        self.d.push(Def { kind, name: text, owner: String::new(), line: self.t[from].line, end: self.last_line(last).max(n.line), at: (n.a, n.b), head: (self.t[from].a, self.t[to - 1].b), up });
        self.d.len() - 1
    }
    fn by_place(&mut self) {
        let mut l: Vec<usize> = (0..self.d.len()).collect();
        l.sort_by_key(|i| self.d[*i].head.0);
        let mut new = vec![0; l.len()];
        for (n, o) in l.iter().enumerate() {
            new[*o] = n;
        }
        self.d = l.iter().map(|o| Def { up: self.d[*o].up.map(|u| new[u]), ..self.d[*o].clone() }).collect();
    }
    /// back over the words that may stand before a definition
    fn front(&self, i: usize, words: &[&str]) -> usize {
        let mut j = i;
        while j > i.saturating_sub(40) {
            if is(self.w(j - 1), words) || (self.t[j - 1].k == K::Str && self.prev(j - 1) == "extern") {
                j -= 1;
            } else if self.l == Rust && self.w(j - 1) == ")" && self.pair[j - 1] < j - 1 && self.prev(self.pair[j - 1]) == "pub" {
                j = self.pair[j - 1] - 1;
            } else {
                break;
            }
        }
        j
    }

    // ------------------------------------------------------------ brackets: Rust, JS, TS, Kotlin, Go, PHP, C, C++, C#, Java

    fn frames(&mut self) {
        let mut work = vec![F { i: 0, end: self.t.len(), ctx: Ctx::Block, up: None, named: true, top: true, more: false }];
        while let Some(mut f) = work.pop() {
            while f.i < f.end {
                let i = f.i;
                let found = match self.l {
                    _ if self.quoted(i) => false,
                    Rust => self.rust(&mut f),
                    Js | Ts => self.js(&mut f),
                    Kotlin => self.kotlin(&mut f),
                    Go => self.go(&mut f),
                    Php => self.php(&mut f),
                    _ => self.clike(&mut f),
                };
                if !found && self.opener(i) && (self.pair[i] > i || self.w(i) == "{") {
                    f.i = self.after(i, f.end);
                    self.nest = Some(self.inside(i, &f));
                } else {
                    f.i = f.i.max(i + 1);
                }
                if let Some(n) = self.nest.take() {
                    work.push(f);
                    work.push(n);
                    break;
                }
            }
        }
    }
    /// the frame of a bracket that belongs to no definition
    fn inside(&self, i: usize, f: &F) -> F {
        let before = self.prev(i);
        let object = matches!(self.l, Js | Ts) && self.w(i) == "{" && !self.two_before(i, "=>") && (is(before, &["=", "(", ",", "[", "?", "|", "&", "return", "default"]) || (before == ":" && f.ctx != Ctx::Block));
        let ctx = if object { Ctx::Object } else if self.w(i) == "{" { Ctx::Block } else { Ctx::Other };
        // createStore({ ... }) at the top: what is in it counts too
        let named = f.named && (object || (self.w(i) == "(" && f.ctx != Ctx::Object && i > 0 && self.id(i - 1)));
        F { i: i + 1, end: self.stop(i, f.end), ctx, up: f.up, named, top: false, more: false }
    }
    /// where a bracket ends; one that never ends goes to the end of what it stands in
    fn stop(&self, open: usize, end: usize) -> usize {
        if self.pair[open] > open { self.pair[open] } else { end.max(open + 1) }
    }
    fn body(&self, open: usize, end: usize, ctx: Ctx, up: usize) -> F {
        F { i: open + 1, end: self.stop(open, end), ctx, up: Some(up), named: false, top: false, more: false }
    }
    fn value(&self, i: usize, end: usize, up: usize, named: bool) -> F {
        F { i, end, ctx: Ctx::Other, up: Some(up), named, top: false, more: false }
    }
    /// from j on: the first { or ; outside of other brackets
    fn open_or_end(&self, mut j: usize, end: usize) -> usize {
        while j < end && !is(self.w(j), &["{", ";"]) {
            j = self.after(j, end);
        }
        j.min(end)
    }
    /// from j on: the ; outside of brackets
    fn semicolon(&self, mut j: usize, end: usize) -> usize {
        while j < end && self.w(j) != ";" {
            j = self.after(j, end);
        }
        j.min(end)
    }

    fn rust(&mut self, f: &mut F) -> bool {
        const FRONT: [&str; 6] = ["pub", "async", "unsafe", "const", "extern", "default"];
        let (i, end) = (f.i, f.end);
        if self.w(i) == "#" {
            let j = i + 1 + (self.w(i + 1) == "!") as usize;
            if self.w(j) == "[" {
                f.i = self.after(j, end);
                return true;
            }
        }
        if !self.id(i) {
            return false;
        }
        let from = self.front(i, &FRONT);
        let (kind, name) = match self.w(i) {
            w @ ("fn" | "struct" | "enum" | "trait" | "mod") if self.id(i + 1) => (kind_of(w, &["fn", "struct", "enum", "trait", "mod"]), i + 1),
            "union" if self.id(i + 1) && is(self.w(i + 2), &["{", "<", "where"]) => ("union", i + 1),
            "type" if self.id(i + 1) && is(self.w(i + 2), &["=", "<", ":", ";", "where"]) => ("type", i + 1),
            "const" if self.id(i + 1) && self.w(i + 2) == ":" && self.w(i + 1) != "_" && !is(self.prev(i), &["<", ",", "*"]) => ("const", i + 1),
            "static" => {
                let j = i + 1 + is(self.w(i + 1), &["mut", "ref"]) as usize;
                if !self.id(j) || self.w(j + 1) != ":" {
                    return false;
                }
                ("static", j)
            }
            "macro_rules" if self.w(i + 1) == "!" && self.id(i + 2) => {
                f.i = self.after(i + 3, end);
                self.add("macro", i + 2, i, i + 3, f.i - 1, f.up);
                return true;
            }
            "impl" if is(self.prev(i), &["", "}", ";", "{", "]", "unsafe", "default"]) => {
                let (mut j, mut name, mut typ) = (self.angle(i + 1, end), None, true);
                while j < end && !is(self.w(j), &["{", ";"]) {
                    match self.w(j) {
                        "for" if self.w(j + 1) != "<" => name = None,
                        // (dyn Any + Send)
                        "where" | "+" => typ = false,
                        "dyn" | "mut" | "const" | "as" | "for" => {}
                        // impl X for [T]
                        "[" if typ => name = (j + 1..self.stop(j, end)).find(|k| self.id(*k) && self.w(k + 1) != ":").or(name),
                        _ if typ && self.id(j) => name = Some(j),
                        _ => {}
                    }
                    j = self.over(j, end);
                }
                let Some(name) = name else { return false };
                let last = self.close(j, end);
                let d = self.add("impl", name, from, j, last, f.up);
                self.d[d].head.1 = self.t[j - 1].b;
                f.i = last + 1;
                if self.w(j) == "{" {
                    self.nest = Some(self.body(j, end, Ctx::Class, d));
                }
                return true;
            }
            _ => return false,
        };
        if is(kind, &["type", "const", "static"]) {
            let j = self.semicolon(name + 1, end);
            let to = if kind == "type" { j } else { (name + 1..j).find(|k| self.w(*k) == "=").unwrap_or(j) };
            let d = self.add(kind, name, from, to, j, f.up);
            f.i = j + 1;
            self.nest = Some(self.value(name + 1, j, d, false));
            return true;
        }
        // (a { can stand in a type: Array<{ 2 * N }>)
        let mut j = name + 1;
        while j < end && !is(self.w(j), &["{", ";"]) {
            j = self.over(j, end);
        }
        let last = if self.w(j) == "{" { self.close(j, end) } else { j };
        let d = self.add(kind, name, from, j, last, f.up);
        f.i = last + 1;
        if self.w(j) == "{" && is(kind, &["fn", "trait", "mod"]) {
            self.nest = Some(self.body(j, end, Ctx::Block, d));
        }
        true
    }

    /// does the statement go on with this word, though it is the first on its line?
    fn goes_on(&self, i: usize) -> bool {
        if i == 0 {
            return false;
        }
        let (p, w) = (self.w(i - 1), self.w(i));
        let twice = is(p, &["+", "-"]) && i > 1 && self.adj(i - 2) && self.w(i - 2) == p;
        let step = is(w, &["+", "-"]) && self.adj(i) && self.w(i + 1) == w;
        (is(p, &["=", "+", "-", "*", "/", "%", "&", "|", "^", "<", ",", "?", ":", "(", "[", "{", ".", "~", "extends", "implements"]) && !twice)
            || self.two_before(i, "=>")
            || (is(w, &[".", "?", ":", "=", "+", "-", "*", "/", "%", "&", "|", "^", "<", ">", ",", ")", "]", "}", "instanceof", "in", "as", "satisfies", "extends", "implements"]) && !step)
    }
    /// a word that begins the next statement
    fn next(&self, i: usize) -> bool {
        self.nl(i) && !self.goes_on(i)
    }
    /// the word after an expression that begins at j. `comma`: a comma ends it, but not one between the types of <a, b>
    fn expression(&self, j: usize, end: usize, comma: bool) -> usize {
        let mut k = j;
        while k < end {
            if (k > j && self.next(k)) || self.w(k) == ";" {
                return k;
            }
            if comma && self.w(k) == "," && !(self.id(k + 1) && is(self.w(k + 2), &[">", "<", "["])) {
                return k;
            }
            k = self.after(k, end);
        }
        end
    }
    /// after the brackets of a function: its { (the { of a type is passed over), or None
    fn body_open(&self, mut j: usize, end: usize) -> Option<usize> {
        let mut typ = false;
        while j < end {
            match self.w(j) {
                ";" => return None,
                "{" if !(typ && (is(self.prev(j), &[":", "|", "&", "<", ","]) || self.two_before(j, "=>"))) => return Some(j),
                "{" => {}
                ":" => typ = true,
                _ if self.next(j) => return None,
                _ => {}
            }
            j = self.over(j, end);
        }
        None
    }
    /// the = after the type of a name, or where the statement ends without one
    fn equals(&self, mut k: usize, end: usize) -> usize {
        while k < end && !(self.w(k) == "=" && !self.two(k, "=>")) && self.w(k) != ";" && !self.next(k) {
            k = self.over(k, end);
        }
        k
    }
    /// is the value at j a function or a class? (class?, the word its body begins with)
    fn made(&self, j: usize, end: usize) -> Option<(bool, usize)> {
        let k = j + (self.w(j) == "async" && !self.two(j + 1, "=>")) as usize;
        if self.w(k) == "function" {
            let p = (k + 1..(k + 5).min(end)).find(|p| is(self.w(*p), &["(", "<"]))?;
            return Some((false, self.body_open(self.after(self.angle(p, end), end), end)?));
        }
        if self.w(k) == "class" && (self.w(k + 1) == "{" || self.id(k + 1)) {
            return Some((true, self.open_or_end(k + 1, end)));
        }
        if self.id(k) && self.two(k + 1, "=>") {
            return Some((false, k + 3));
        }
        let p = self.angle(k, end);
        if self.w(p) != "(" {
            return None;
        }
        let mut q = self.after(p, end);
        if self.w(q) == ":" {
            // (a): type => ...
            q += 1;
            for _ in 0..80 {
                if self.two(q, "=>") {
                    break;
                }
                if q >= end || is(self.w(q), &[";", ",", "="]) {
                    return None;
                }
                q = self.over(q, end);
            }
        }
        self.two(q, "=>").then_some((false, q + 2))
    }
    /// a name whose value begins at `v`: a function or class with its body (`made`: what they are called), or, only when `plain`
    /// says what to call it, anything else
    #[allow(clippy::too_many_arguments)]
    fn named(&mut self, f: &mut F, name: usize, from: usize, v: usize, made: (&'static str, &'static str), plain: Option<&'static str>, comma: bool) -> Option<usize> {
        let end = f.end;
        if let Some((class, open)) = self.made(v, end) {
            let block = self.w(open) == "{";
            let stop = if block { self.after(open, end) } else { self.expression(open, end, comma) };
            let d = self.add(if class { made.1 } else { made.0 }, name, from, open.min(stop), stop - 1, f.up);
            f.i = stop;
            self.nest = Some(if block { self.body(open, end, if class { Ctx::Class } else { Ctx::Block }, d) } else { self.value(open, stop, d, false) });
            return Some(d);
        }
        let kind = plain?;
        let stop = self.expression(v, end, comma);
        let d = self.add(kind, name, from, if stop - v > 12 || self.opener(v) { v } else { stop }, stop - 1, f.up);
        f.i = stop;
        self.nest = Some(self.value(v, stop, d, f.named));
        Some(d)
    }

    fn js(&mut self, f: &mut F) -> bool {
        const FRONT: [&str; 14] = ["export", "default", "async", "declare", "abstract", "static", "get", "set", "public", "private", "protected", "readonly", "override", "accessor"];
        let (i, end) = (f.i, f.end);
        let more = std::mem::take(&mut f.more) && self.prev(i) == ",";
        if f.ctx == Ctx::Class && (is(self.prev(i), &["{", ";", "}"]) || self.next(i)) {
            return self.member(f, &FRONT);
        }
        // functions in an object
        if f.ctx == Ctx::Object {
            let key = f.named && is(self.prev(i), &["{", ","]);
            let mut j = if key { i } else { end };
            while is(self.w(j), &["async", "get", "set"]) && !is(self.w(j + 1), &["(", ":", ",", "}"]) {
                j += 1;
            }
            j += (self.w(j) == "*") as usize;
            let key = j < end && matches!(self.t[j].k, K::Id | K::Str);
            if key && is(self.w(j + 1), &["(", "<"]) {
                if let Some(o) = self.body_open(self.after(self.angle(j + 1, end), end), end) {
                    f.i = self.after(o, end);
                    let d = self.add("method", j, i, o, f.i - 1, f.up);
                    self.nest = Some(self.body(o, end, Ctx::Block, d));
                    return true;
                }
            }
            if key && self.w(j + 1) == ":" && self.named(f, j, i, j + 2, ("method", "class"), None, true).is_some() {
                return true;
            }
            // { a: class B {} }
            if !is(self.w(i), &["function", "class"]) || self.prev(i) != ":" {
                return false;
            }
        }
        if !self.id(i) || self.prev(i) == "." {
            return false;
        }
        let mut from = self.front(i, &FRONT);
        if self.w(i) == "enum" && self.prev(from) == "const" {
            from = self.front(from - 1, &FRONT);
        }
        let start = is(self.prev(from), &["", ";", "{", "}", ")", ":"]) || self.nl(from);
        let default = (from..i).any(|k| self.w(k) == "default");
        match self.w(i) {
            "function" => {
                let star = (self.w(i + 1) == "*") as usize;
                let own = self.id(i + 1 + star);
                let p = self.angle(i + 1 + star + own as usize, end);
                if !(own || default) || self.w(p) != "(" {
                    return false;
                }
                let q = self.after(p, end);
                let open = self.body_open(q, end);
                f.i = open.map_or_else(|| self.expression(q, end, false), |o| self.after(o, end));
                let d = self.add("function", if own { i + 1 + star } else { i }, from, open.unwrap_or(f.i), f.i - 1, f.up);
                if !own {
                    self.d[d].name = "default".into();
                }
                self.nest = open.map(|o| self.body(o, end, Ctx::Block, d));
                true
            }
            "class" => {
                let own = self.id(i + 1) && !is(self.w(i + 1), &["extends", "implements"]);
                let mut o = i + 1 + own as usize;
                if !(own || default) || !(is(self.w(o), &["{", "<", "extends", "implements"])) {
                    return false;
                }
                while o < end && !is(self.w(o), &["{", ";"]) {
                    o = self.over(o, end);
                }
                if self.w(o) != "{" {
                    return false;
                }
                f.i = self.after(o, end);
                let d = self.add("class", if own { i + 1 } else { i }, from, o, f.i - 1, f.up);
                if !own {
                    self.d[d].name = "default".into();
                }
                self.nest = Some(self.body(o, end, Ctx::Class, d));
                true
            }
            "const" | "let" | "var" if self.id(i + 1) && self.w(i + 1) != "enum" => self.declared(f, i + 1, from),
            "const" | "let" | "var" if is(self.w(i + 1), &["{", "["]) => {
                // const [a, b = 1] = ..., { c, d: e } = ...: every name (but what is only brought in from another file)
                let close = self.close(i + 1, end);
                let top = f.top && f.ctx == Ctx::Block;
                let from_file = is(self.w(close + 2), &["require", "import"]) || (self.w(close + 2) == "await" && self.w(close + 3) == "import");
                let stop = self.expression(i + 1, end, true);
                for k in i + 2..close {
                    if top && !from_file && self.id(k) && is(self.w(k + 1), &[",", "}", "]", "="]) && is(self.prev(k), &["{", "[", ",", ":", "."]) {
                        self.add("const", k, from, stop, stop - 1, f.up);
                    }
                }
                self.nest = Some(F { i: close + 1, end: stop.max(close + 1), ctx: Ctx::Other, up: f.up, named: false, top: false, more: false });
                f.i = stop.max(close + 1);
                f.more = self.w(f.i) == ",";
                f.i += f.more as usize;
                true
            }
            _ if more => self.declared(f, i, i),
            w @ ("interface" | "enum") if self.l == Ts && start && self.id(i + 1) => {
                let kind = kind_of(w, &["interface", "enum"]);
                let o = self.open_or_end(i + 2, end);
                f.i = self.after(o, end);
                self.add(kind, i + 1, from, o, f.i - 1, f.up);
                true
            }
            "type" if self.l == Ts && start && self.id(i + 1) && self.w(self.angle(i + 2, end)) == "=" => {
                f.i = self.expression(self.angle(i + 2, end) + 1, end, false);
                let to = (i + 2..f.i).find(|k| self.w(*k) == "{").unwrap_or(f.i);
                self.add("type", i + 1, from, to, f.i - 1, f.up);
                true
            }
            "namespace" | "module" if self.l == Ts && start && self.id(i + 1) => {
                let o = self.open_or_end(i + 2, end);
                if self.w(o) != "{" {
                    return false;
                }
                f.i = self.after(o, end);
                let d = self.add("namespace", i + 1, from, o, f.i - 1, f.up);
                self.nest = Some(F { top: true, named: true, ..self.body(o, end, Ctx::Block, d) });
                true
            }
            // exports.a = , A.prototype.b = function, a = class { ... }
            _ if start && f.ctx == Ctx::Block && from == i && is(self.w(i + 1), &[".", "="]) => {
                let mut j = i;
                while self.w(j + 1) == "." && (self.id(j + 2) || (self.w(j + 2) == "#" && self.id(j + 3))) {
                    j += 2 + !self.id(j + 2) as usize;
                }
                if self.w(j + 1) != "=" || self.two(j + 1, "==") || self.two(j + 1, "=>") {
                    return false;
                }
                // (module.exports = {...} is the module itself, module.exports = function has no better name)
                let module = self.w(j) == "exports" && self.w(i) == "module";
                let owner: Vec<&str> = (i..j).filter(|k| self.id(*k)).map(|k| self.w(k)).filter(|w| module || !is(w, &["prototype", "this", "exports", "module", "window", "globalThis"])).collect();
                let owner = owner.join(".");
                let exports = (f.top && j > i && self.w(j - 2) == "exports").then_some("const");
                match self.named(f, j, i, j + 2, ("function", "class"), exports, false) {
                    Some(d) => {
                        self.d[d].owner = owner;
                        true
                    }
                    None => false,
                }
            }
            _ => false,
        }
    }
    /// JS: a member of a class
    fn member(&mut self, f: &mut F, words: &[&str]) -> bool {
        let (i, end) = (f.i, f.end);
        let mut j = i;
        while self.w(j) == "@" {
            j += 2;
            while self.w(j) == "." {
                j += 2;
            }
            j = if self.w(j) == "(" { self.after(j, end) } else { j };
        }
        let from = j;
        while j + 1 < end && is(self.w(j), words) && !is(self.w(j + 1), &["(", "=", ";", ":", "?", "!", "<", "}"]) {
            j += 1;
        }
        if self.w(j) == "{" {
            // static { ... }
            f.i = self.after(j, end);
            self.nest = Some(F { i: j + 1, end: self.stop(j, end), ctx: Ctx::Block, up: f.up, named: false, top: false, more: false });
            return true;
        }
        j += (self.w(j) == "*") as usize;
        j += (self.w(j) == "#") as usize;
        if j >= end || (self.t[j].k == K::P && self.w(j) != "[") {
            f.i = j.max(i + 1);
            return true;
        }
        let name = j + (self.w(j) == "[") as usize;
        let mut k = self.after(j, end);
        k += is(self.w(k), &["?", "!"]) as usize;
        if is(self.w(k), &["(", "<"]) {
            let mut stop = self.after(self.angle(k, end), end);
            let open = self.body_open(stop, end);
            while open.is_none() && stop < end && self.w(stop) != ";" && !self.next(stop) {
                stop = self.after(stop, end);
            }
            f.i = open.map_or(stop, |o| self.after(o, end));
            let d = self.add("method", name, from, open.unwrap_or(stop), f.i - 1, f.up);
            if name > j {
                // [Symbol.iterator]() { ... }
                self.d[d].name = self.s[self.t[j].a..self.t[self.pair[j].max(j)].b].into();
            }
            self.nest = open.map(|o| self.body(o, end, Ctx::Block, d));
            return true;
        }
        // a field: only one that holds a function is a definition
        k = if self.w(k) == ":" { self.equals(k, end) } else { k };
        if self.w(k) == "=" && self.named(f, name, from, k + 1, ("method", "class"), None, false).is_some() {
            return true;
        }
        f.i = (k + (self.w(k) == "=") as usize).max(i + 1);
        true
    }
    /// JS: one name of const, let or var
    fn declared(&mut self, f: &mut F, name: usize, from: usize) -> bool {
        let end = f.end;
        let mut k = name + 1 + (self.w(name + 1) == "!") as usize;
        k = if self.w(k) == ":" { self.equals(k, end) } else { k };
        // (inside of functions only what holds a function counts)
        let plain = (f.top && f.ctx == Ctx::Block).then_some("const");
        if self.w(k) == "=" && !self.two(k, "==") {
            if self.named(f, name, from, k + 1, ("function", "class"), plain, true).is_none() {
                f.i = self.expression(k + 1, end, true);
                self.nest = Some(F { i: k + 1, end: f.i, ctx: Ctx::Other, up: f.up, named: false, top: false, more: false });
            }
        } else {
            if let Some(kind) = plain.filter(|_| k >= end || self.nl(k) || is(self.w(k), &[";", ","])) {
                self.add(kind, name, from, k, k - 1, f.up);
            }
            f.i = k;
        }
        f.more = self.w(f.i) == ",";
        f.i += f.more as usize;
        true
    }

    fn kotlin(&mut self, f: &mut F) -> bool {
        const FRONT: [&str; 29] = ["public", "private", "internal", "protected", "open", "abstract", "final", "override", "suspend", "inline", "noinline", "crossinline", "tailrec", "operator", "infix", "external", "data", "sealed", "enum", "annotation", "inner", "value", "companion", "const", "lateinit", "expect", "actual", "vararg", "fun"];
        let (i, end) = (f.i, f.end);
        if !self.id(i) || is(self.prev(i), &[".", ":"]) {
            return false;
        }
        let from = self.front(i, &FRONT);
        match self.w(i) {
            "fun" if self.w(i + 1) != "interface" => {
                let Some((name, p)) = self.kotlin_name(i, end).filter(|x| self.w(x.1) == "(") else { return false };
                let mut j = self.after(p, end);
                while j < end && !is(self.w(j), &["{", "=", ";"]) && !self.next(j) {
                    j = self.after(j, end);
                }
                let (last, nest) = match self.w(j) {
                    "{" => (self.after(j, end), Some((j + 1, self.stop(j, end)))),
                    "=" => {
                        let e = self.expression(j + 1, end, false);
                        (e, Some((j + 1, e)))
                    }
                    _ => (j, None),
                };
                let d = self.add("fun", name, from, j, last - 1, f.up);
                if self.prev(name) == "." {
                    // fun String.name()
                    let mut k = name - 2;
                    k -= (self.w(k) == "?") as usize;
                    k = if self.w(k) == ">" { self.angle_back(k).max(1) - 1 } else { k };
                    self.d[d].owner = self.w(k).to_string();
                }
                f.i = last;
                self.nest = nest.map(|(a, b)| F { i: a, end: b, ctx: Ctx::Block, up: Some(d), named: false, top: false, more: false });
                true
            }
            w @ ("class" | "interface" | "object") => {
                let kind = kind_of(w, &["class", "interface", "object"]);
                let own = self.id(i + 1) && !self.nl(i + 1);
                if !own && !(kind == "object" && self.prev(i) == "companion") {
                    return false;
                }
                let mut j = self.angle(i + 1 + own as usize, end);
                while j < end && !is(self.w(j), &["{", ";"]) && !(self.next(j) && !is(self.w(j), &["constructor", "where"]) && self.w(j + 1) != "constructor") {
                    j = self.after(j, end);
                }
                let open = self.w(j) == "{";
                f.i = if open { self.after(j, end) } else { j };
                let d = self.add(kind, if own { i + 1 } else { i }, from, j, f.i - 1, f.up);
                if !own {
                    self.d[d].name = "Companion".into();
                }
                self.nest = open.then(|| self.body(j, end, Ctx::Class, d));
                true
            }
            "typealias" if self.id(i + 1) => {
                f.i = self.expression(i + 1, end, false);
                self.add("typealias", i + 1, from, f.i, f.i - 1, f.up);
                true
            }
            "constructor" if f.ctx == Ctx::Class && self.w(i + 1) == "(" => {
                let mut j = self.after(i + 1, end);
                while j < end && self.w(j) != "{" && !self.next(j) {
                    j = self.after(j, end);
                }
                f.i = if self.w(j) == "{" { self.after(j, end) } else { j };
                self.add("constructor", i, from, j, f.i - 1, f.up);
                true
            }
            w @ ("val" | "var") if f.top || f.ctx == Ctx::Class => {
                let kind = kind_of(w, &["val", "var"]);
                let Some((name, k)) = self.kotlin_name(i, end) else { return false };
                let mut e = self.expression(k, end, false).max(name + 1);
                // its get() and set() on the lines after it
                loop {
                    let g = e + is(self.w(e), &["private", "protected", "internal"]) as usize;
                    if !is(self.w(g), &["get", "set"]) || !(self.w(g + 1) == "(" || self.nl(g + 1)) {
                        break;
                    }
                    let mut x = if self.w(g + 1) == "(" { self.after(g + 1, end) } else { g + 1 };
                    while x < end && !is(self.w(x), &["{", "="]) && !self.next(x) {
                        x = self.after(x, end);
                    }
                    e = match self.w(x) {
                        "{" => self.after(x, end),
                        "=" => self.expression(x + 1, end, false),
                        _ => x,
                    };
                }
                let to = (k..e).find(|x| is(self.w(*x), &["=", "{", "by"])).unwrap_or(e);
                self.add(kind, name, from, to, e - 1, f.up);
                f.i = name + 1;
                true
            }
            _ => false,
        }
    }
    /// Kotlin: the last word before ( : = or the next line, and what comes after it
    fn kotlin_name(&self, i: usize, end: usize) -> Option<(usize, usize)> {
        let (mut k, mut last) = (self.angle(i + 1, end), None);
        while k < end && (k == i + 1 || !self.nl(k)) {
            if self.id(k) && self.w(k) != "by" {
                last = Some(k);
                k += 1;
            } else if is(self.w(k), &[".", "?"]) {
                k += 1;
            } else {
                let a = self.angle(k, end);
                if a == k {
                    break;
                }
                k = a;
            }
        }
        last.map(|n| (n, k))
    }

    /// only what stands at the outside of the file: Go has no other named functions
    fn go(&mut self, f: &mut F) -> bool {
        let (i, end) = (f.i, f.end);
        let start = self.nl(i) || self.prev(i) == ";";
        match self.w(i) {
            "func" if start => {
                let (mut name, mut owner) = (i + 1, String::new());
                if self.w(i + 1) == "(" {
                    name = self.after(i + 1, end);
                    // (s *Server[T])
                    let mut k = i + 2;
                    while k + 1 < name {
                        if self.id(k) {
                            owner = self.w(k).into();
                        }
                        k = self.after(k, end);
                    }
                }
                if !self.id(name) {
                    return false;
                }
                // (`struct {` and `interface {` in a type are no body)
                let mut j = name + 1;
                while j < end && !(self.nl(j) && !is(self.prev(j), &[",", "(", "."])) && !(self.w(j) == "{" && !is(self.prev(j), &["struct", "interface"])) {
                    j = self.after(j, end);
                }
                f.i = if self.w(j) == "{" { self.after(j, end) } else { j };
                let d = self.add(if owner.is_empty() { "func" } else { "method" }, name, i, j, f.i - 1, None);
                self.d[d].owner = owner;
            }
            w @ ("type" | "var" | "const") if start => {
                let kind = kind_of(w, &["type", "var", "const"]);
                let group = self.w(i + 1) == "(";
                let (mut k, stop) = if group { (i + 2, self.pair[i + 1].max(i + 2)) } else { (i + 1, end) };
                while k < stop {
                    let mut e = self.after(k, stop);
                    while e < stop && !self.nl(e) && self.w(e) != ";" {
                        e = self.after(e, stop);
                    }
                    let from = if group { k } else { i };
                    if kind == "type" && self.id(k) {
                        // type List[T any] struct {
                        let mut v = if self.w(k + 1) == "[" && self.id(k + 2) && self.w(k + 3) != "]" { self.after(k + 1, stop) } else { k + 1 };
                        v += (self.w(v) == "=") as usize;
                        let what = match self.w(v) {
                            "struct" => "struct",
                            "interface" => "interface",
                            _ => "type",
                        };
                        let to = if self.w(v + 1) == "{" { v + 1 } else { e };
                        let d = self.add(what, k, from, to, e - 1, None);
                        if what == "interface" && to < e {
                            for m in to + 1..self.stop(to, end) {
                                if self.nl(m) && self.id(m) && self.w(m + 1) == "(" {
                                    let mut x = self.after(m + 1, stop);
                                    while x < self.stop(to, end) && !self.nl(x) {
                                        x = self.after(x, stop);
                                    }
                                    self.add("method", m, m, x, x - 1, Some(d));
                                }
                            }
                        }
                    } else if kind != "type" {
                        let mut n = k;
                        while self.id(n) {
                            if self.w(n) != "_" {
                                let to = (n..e).find(|x| self.opener(*x)).unwrap_or(e);
                                self.add(kind, n, from, to, e - 1, None);
                            }
                            if self.w(n + 1) != "," {
                                break;
                            }
                            n += 2;
                        }
                    }
                    k = e + (self.w(e) == ";") as usize;
                    if !group {
                        break;
                    }
                }
                f.i = if group { stop + 1 } else { k };
            }
            _ => f.i = self.after(i, end),
        }
        true
    }

    fn php(&mut self, f: &mut F) -> bool {
        const FRONT: [&str; 7] = ["public", "private", "protected", "static", "final", "abstract", "readonly"];
        let (i, end) = (f.i, f.end);
        if self.w(i) == "#" && self.w(i + 1) == "[" {
            f.i = self.after(i + 1, end);
            return true;
        }
        if self.w(i) == "class" && self.prev(i) == "new" {
            // new class(...) extends Base { ... }
            let j = self.open_or_end(i + 1, end);
            f.i = self.after(j, end);
            self.nest = (self.w(j) == "{").then(|| F { i: j + 1, end: self.stop(j, end), ctx: Ctx::Class, up: f.up, named: false, top: false, more: false });
            return true;
        }
        // ($class, ->class, ::class, use function a\b)
        if !self.id(i) || (is(self.prev(i), &["$", "use", "\\"]) || self.two_before(i, "->") || self.two_before(i, "::")) {
            return false;
        }
        let from = self.front(i, &FRONT);
        match self.w(i).to_ascii_lowercase().as_str() {
            "function" => {
                let name = i + 1 + (self.w(i + 1) == "&") as usize;
                if !self.id(name) || self.w(name + 1) != "(" {
                    return false;
                }
                let j = self.open_or_end(name + 1, end);
                f.i = self.after(j, end);
                let d = self.add(if f.ctx == Ctx::Class { "method" } else { "function" }, name, from, j, f.i - 1, f.up);
                self.nest = (self.w(j) == "{").then(|| self.body(j, end, Ctx::Block, d));
                true
            }
            w @ ("class" | "interface" | "trait" | "enum") if self.id(i + 1) && !is(self.w(i + 1), &["extends", "implements"]) && (w != "enum" || is(self.w(i + 2), &["{", ":", "implements"])) => {
                let kind = kind_of(w, &["class", "interface", "trait", "enum"]);
                let j = self.open_or_end(i + 2, end);
                if self.w(j) != "{" {
                    return false;
                }
                f.i = self.after(j, end);
                let d = self.add(kind, i + 1, from, j, f.i - 1, f.up);
                self.nest = Some(self.body(j, end, Ctx::Class, d));
                true
            }
            "namespace" if self.id(i + 1) => {
                let j = self.open_or_end(i + 1, end);
                let name = self.s[self.t[i + 1].a..self.t[j - 1].b].to_string();
                let d = self.add("namespace", j - 1, i, j, j - 1, None);
                self.d[d].name = name;
                f.i = j + (self.w(j) == ";") as usize;
                true
            }
            "const" => {
                let j = self.semicolon(i + 1, end);
                for k in i + 2..j {
                    if self.w(k) == "=" && self.id(k - 1) && !self.two(k, "=>") && !self.two(k, "==") {
                        self.add("const", k - 1, from, j, j, f.up);
                    }
                }
                f.i = j;
                true
            }
            "define" if self.w(i + 1) == "(" && self.t.get(i + 2).is_some_and(|t| t.k == K::Str) && self.w(i + 3) == "," => {
                f.i = self.after(i + 1, end);
                self.add("const", i + 2, i, f.i, f.i - 1, f.up);
                true
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------ C, C++, C#, Java: one statement at a time

    fn clike(&mut self, f: &mut F) -> bool {
        const FRONT: [&str; 40] = ["public", "private", "protected", "internal", "static", "final", "abstract", "sealed", "virtual", "override", "async", "extern", "inline", "constexpr", "consteval", "constinit", "explicit", "friend", "mutable", "volatile", "const", "unsafe", "readonly", "partial", "new", "strictfp", "synchronized", "native", "transient", "default", "file", "required", "typedef", "register", "thread_local", "_Thread_local", "__extension__", "export", "__inline", "__forceinline"];
        // (brackets after these are no parameters)
        const NOT: [&str; 14] = ["__attribute__", "__declspec", "alignas", "_Alignas", "decltype", "noexcept", "throw", "__asm__", "asm", "explicit", "requires", "typeof", "__typeof__", "_Static_assert"];
        const WORDS: [&str; 16] = ["if", "for", "while", "switch", "return", "catch", "sizeof", "do", "else", "try", "case", "throw", "delete", "lock", "foreach", "using"];
        const LABELS: [&str; 6] = ["public", "private", "protected", "signals", "slots", "Q_SIGNALS"];
        let (c, cpp, cs, java) = (matches!(self.l, C | Cpp), self.l == Cpp, self.l == Cs, self.l == Java);
        let end = f.end;
        // what stands before a statement
        while f.i < end {
            let i = f.i;
            f.i = match self.w(i) {
                ";" | "}" | ")" | "]" | "," => i + 1,
                "[" if cs || self.w(i + 1) == "[" => self.after(i, end),
                "@" if java && self.w(i + 1) != "interface" => self.note(i, end),
                "template" if cpp => self.angle(i + 1, end).max(i + 1),
                w if c && is(w, &LABELS) && self.w(i + 1) == ":" && !self.two(i + 1, "::") => i + 2,
                w if c && is(w, &LABELS) && is(self.w(i + 1), &["slots", "Q_SLOTS"]) && self.w(i + 2) == ":" => i + 3,
                _ => break,
            };
        }
        let start = f.i;
        if start >= end {
            return true;
        }
        let mut m = start;
        while m < end {
            m = if is(self.w(m), &FRONT) && (self.w(m + 1) != "(" || (cs && is(self.w(m), &["public", "private", "protected", "internal", "static", "async"]))) {
                m + 1
            } else if java && self.w(m) == "@" && self.w(m + 1) != "interface" {
                self.note(m, end)
            } else if java && self.w(m) == "non" && self.w(m + 1) == "-" {
                m + 3
            } else if self.t[m].k == K::Str && m > start && self.w(m - 1) == "extern" {
                m + 1
            } else {
                break;
            };
        }
        if m >= end {
            f.i = end;
            return true;
        }
        let has = |p: &Self, w: &str| (start..m).any(|k| p.w(k) == w);
        if self.w(m) == "{" {
            // extern "C" { ... }, static { ... }
            f.i = self.after(m, end);
            if has(self, "extern") {
                self.nest = Some(F { i: m + 1, end: self.stop(m, end), ..*f });
            }
            return true;
        }
        let past = |p: &Self, j: usize| (p.semicolon(j, end) + 1).min(end);

        // the statement up to its { or ; or = (C#: =>)
        let typ = m + (java && self.w(m) == "@") as usize;
        let type_word = match self.w(typ) {
            "struct" | "union" | "enum" => true,
            "class" => self.l != C,
            "interface" => !c,
            "record" => !c && ((self.id(typ + 1) && is(self.w(typ + 2), &["(", "{", "<", ":", ";"])) || is(self.w(typ + 1), &["struct", "class"])),
            _ => false,
        };
        let (mut j, mut paren, mut oper) = (m, None::<usize>, None::<(usize, usize)>);
        while j < end {
            match self.w(j) {
                "{" | ";" | "}" => break,
                "=" if self.two(j, "==") => j += 2,
                "=" => break,
                "(" => {
                    // (C#: (int, string) Pair() begins with a type)
                    if paren.is_none() && !is(self.prev(j), &NOT) && !(cs && j == m) {
                        let k = self.after(j, end);
                        let own = f.up.is_some_and(|u| self.d[u].name == self.w(m));
                        // MACRO(x) on a line of its own
                        if c && oper.is_none() && j == m + 1 && !own && self.id(m) && self.id(k) && self.nl(k) && !(self.w(k + 1) == "(" && is(self.w(self.after(k + 1, end)), &[";", "{"])) {
                            f.i = k;
                            return true;
                        }
                        // PyAPI_FUNC(int) name(...), OLD(3.1) static int name(...): these are no parameters
                        let w = self.w(k);
                        let goes_on = self.id(k + 1) || is(self.w(k + 1), &["*", "&", ":", "<", ";", "=", "["]) || (j == m + 1 && self.w(k + 1) == "(");
                        let after = ["const", "noexcept", "volatile", "override", "final", "throw", "try", "requires"].contains(&w) || w.starts_with("__") || (j != m + 1 && !w.contains(|c: char| c.is_lowercase()));
                        if c && k < end && self.id(k) && self.id(j - (j > m) as usize) && goes_on && !after && !own && oper.is_none() && !is(self.prev(j), &WORDS) && self.old_style(j, end).is_none() {
                            j = k;
                            continue;
                        }
                        paren = Some(j);
                    }
                    j = self.after(j, end);
                }
                "operator" if paren.is_none() && (cpp || cs) => {
                    let mut k = j + 1 + if self.w(j + 1) == "(" && self.w(j + 2) == ")" { 2 } else { 0 };
                    while k < end && !is(self.w(k), &["(", ";"]) {
                        k += 1;
                    }
                    oper = Some((j, k));
                    j = k;
                }
                ":" if self.two(j, "::") => j += 2,
                // Foo() : a(1), b{2} { ... }
                ":" if cpp && paren.is_some() && !type_word => {
                    j += 1;
                    loop {
                        while self.id(j) || is(self.w(j), &[":", "."]) {
                            j += 1;
                        }
                        j = self.angle(j, end);
                        if !is(self.w(j), &["(", "{"]) {
                            break;
                        }
                        j = self.after(j, end);
                        while self.w(j) == "." {
                            j += 1;
                        }
                        if self.w(j) != "," {
                            break;
                        }
                        j += 1;
                    }
                }
                // Q_OBJECT public:
                ":" if c && f.ctx == Ctx::Class && j > start && is(self.w(j - 1), &LABELS) => {
                    f.i = j + 1;
                    return true;
                }
                "@" if java && j != m => j = self.note(j, end),
                _ => j = self.over(j, end),
            }
        }
        if j >= end || self.w(j) == "}" {
            f.i = j.min(end).max(start + 1);
            return true;
        }
        let stop = kind_of(self.w(j), &["{", ";", "="]);
        let arrow = cs && self.two(j, "=>");
        let typedef = has(self, "typedef");
        let member = f.ctx == Ctx::Class;

        match self.w(m) {
            "namespace" if cpp || cs => {
                if stop != "{" && !(cs && stop == ";") {
                    f.i = past(self, j);
                    return true;
                }
                // (C#: namespace X; is for the rest of the file)
                let inner = if stop == "{" { self.stop(j, end) } else { end };
                f.i = (inner + 1).min(end);
                let mut up = f.up;
                if j > m + 1 {
                    let name = self.s[self.t[m + 1].a..self.t[j - 1].b].to_string();
                    let d = self.add("namespace", j - 1, start, j, inner, f.up);
                    self.d[d].name = name;
                    up = Some(d);
                }
                self.nest = Some(F { i: j + 1, end: inner, ctx: Ctx::Block, up, named: false, top: true, more: false });
                return true;
            }
            "using" | "import" | "package" | "static_assert" | "_Static_assert" | "goto" => {
                f.i = past(self, j);
                if cpp && stop == "=" && self.id(m + 1) {
                    self.add("type", m + 1, start, f.i - 1, f.i - 1, f.up);
                }
                return true;
            }
            _ => {}
        }

        if type_word {
            // its name: the last word before : { < ( final extends ...
            let mut k = typ + 1 + is(self.w(typ + 1), &["class", "struct"]) as usize;
            let mut name = None;
            while k < j && !(self.w(k) == ":" && !self.two(k, "::")) && !is(self.w(k), &["final", "extends", "implements", "permits", "where", "sealed"]) {
                if self.two(k, "::") {
                    k += 2;
                } else if self.id(k) && !is(self.w(k), &NOT) {
                    name = Some(k);
                    k += 1;
                } else if self.w(k) == "(" && name.is_some() && !is(self.w(k - 1), &NOT) {
                    break;
                } else {
                    k = self.over(k, end);
                }
            }
            // (`struct foo *bar(int x) {` is a function, `struct foo x = {` a variable)
            let function = c && paren.is_some_and(|p| p >= k);
            let record = self.w(typ) == "record";
            if (stop == "{" && !function) || (stop == ";" && record) {
                let kind = kind_of(self.w(typ), &["class", "struct", "union", "enum", "interface", "record"]);
                f.i = self.after(j, end);
                let d = name.map(|n| self.add(kind, n, start, j, f.i - 1, f.up));
                if stop == "{" && (kind != "enum" || java) {
                    // (Java: after its constants and a ; an enum is a class)
                    let from = if kind == "enum" { self.semicolon(j + 1, self.stop(j, end)) + 1 } else { j + 1 };
                    if from < self.stop(j, end) {
                        self.nest = Some(F { i: from, end: self.stop(j, end), ctx: Ctx::Class, up: d.or(f.up), named: false, top: false, more: false });
                    }
                }
                // struct { ... } name;
                let e = self.semicolon(f.i, end);
                if c && stop == "{" && (f.i..e).all(|x| !is(self.w(x), &["{", "("]) || is(self.prev(x), &NOT)) {
                    if let Some(n) = (f.i..e).rev().find(|x| self.id(*x)).filter(|n| typedef && d.is_none_or(|d| self.d[d].name != self.w(*n))) {
                        self.add("type", n, start, j, e, f.up);
                    }
                    f.i = (e + 1).min(end);
                }
                return true;
            }
        }

        if let (false, Some(p), Some(k)) = (typedef, paren, paren.filter(|p| *p > m).and_then(|p| self.old_style(p, end))) {
            f.i = self.after(k, end);
            self.add("function", p - 1, start, self.after(p, end), f.i - 1, f.up);
            return true;
        }
        f.i = if stop == "{" { self.after(j, end) } else { past(self, j) };
        if stop == "{" && self.pair[j] == j {
            // (its end is missing: what comes after it is still looked at)
            f.i = j + 1;
            f.top = false;
        }
        let paren = paren.or(oper.map(|o| o.1).filter(|p| self.w(*p) == "("));
        let Some(p) = paren else { return self.plain(f, (start, m, j), stop, arrow, typedef, type_word) };

        // int (*name)(int)
        if c && oper.is_none() && p > m && is(self.w(p + 1), &["*", "^"]) {
            if let Some(n) = (p + 2..self.pair[p].max(p + 2)).find(|x| self.id(*x)) {
                if stop == "{" && self.w(n + 1) == "(" {
                    // void (*choose(int n))(int) { ... }
                    self.add("function", n, start, j, f.i - 1, f.up);
                } else if typedef {
                    self.add("type", n, start, j, j, f.up);
                } else if f.top && stop != "{" && !has(self, "extern") {
                    self.add("variable", n, start, j, f.i - 1, f.up);
                }
            }
            return true;
        }
        if typedef {
            if self.id(p.saturating_sub(1)) {
                self.add("type", p - 1, start, j, j, f.up);
            }
            return true;
        }
        let mut n = match oper {
            Some((o, _)) => o,
            None if p == 0 => return true,
            None if self.w(p - 1) == ">" => self.angle_back(p - 1).saturating_sub(1),
            None => p - 1,
        };
        if !self.id(n) || n < m || is(self.w(n), &WORDS) {
            return true;
        }
        // Foo::~Foo, a::b::c, IFoo.Bar
        let mut owner = String::new();
        let tilde = n > m && self.w(n - 1) == "~";
        let mut a = n - tilde as usize;
        while a > m + 1 && (self.two(a - 2, "::") || (cs && self.w(a - 1) == ".")) {
            let mut o = if self.w(a - 1) == "." { a - 2 } else { a.saturating_sub(3) };
            if self.w(o) == ">" {
                o = self.angle_back(o).saturating_sub(1);
            }
            if !self.id(o) || o < m {
                break;
            }
            owner = if owner.is_empty() { self.w(o).into() } else { format!("{}::{}", self.w(o), owner) };
            a = o;
        }
        let own = (member && f.up.is_some_and(|u| self.d[u].name == self.w(n))) || (!owner.is_empty() && owner.rsplit("::").next() == Some(self.w(n)));
        let typed = a > m || own || tilde || oper.is_some();
        let kind = if cs && self.w(m) == "delegate" {
            "delegate"
        } else if stop == "{" || arrow {
            if own && !tilde {
                "constructor"
            } else if member || !owner.is_empty() {
                "method"
            } else {
                "function"
            }
        } else if stop == "=" {
            // = 0, = default, = delete; else a variable whose type has brackets
            if !c || !(self.w(j + 1) == "0" || is(self.w(j + 1), &["default", "delete"])) {
                return true;
            }
            "declaration"
        } else if c && typed && (member || f.top) {
            // (Foo x(1); is a variable)
            if self.t.get(p + 1).is_some_and(|t| matches!(t.k, K::Num | K::Str)) { "variable" } else { "declaration" }
        } else if !c && member && typed {
            "method"
        } else {
            return true;
        };
        let mut text = None;
        if let Some((o, k)) = oper {
            text = Some(self.s[self.t[o].a..self.t[k.max(o + 2) - 1].b].to_string());
            n = o;
        } else if tilde {
            text = Some(format!("~{}", self.w(n)));
        } else if !typed {
            // TEST(Foo, bar) { ... } in C and C++; main() { ... }
            if !c {
                return true;
            }
            if !self.w(n).chars().any(char::is_lowercase) {
                text = Some(self.s[self.t[n].a..self.t[self.pair[p].max(p)].b].split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
        let last = if stop == "{" { self.close(j, end) } else { f.i - 1 };
        let d = self.add(kind, n, start, j, last, f.up);
        self.d[d].owner = owner;
        if let Some(t) = text {
            self.d[d].name = t;
        }
        true
    }
    /// C as it once was: int old(a, b) int a; char *b; { ... }: where its { stands
    fn old_style(&self, p: usize, end: usize) -> Option<usize> {
        let b = self.after(p, end);
        if self.l != C || !self.id(b) || !(self.id(b + 1) || self.w(b + 1) == "*") || b < p + 3 || !(p + 1..b - 1).all(|k| self.id(k) || self.w(k) == ",") {
            return None;
        }
        let k = (b..end.min(b + 400)).find(|k| is(self.w(*k), &["{", "}", "(", "="]))?;
        (self.w(k) == "{" && self.w(k - 1) == ";").then_some(k)
    }
    /// C and its like: a statement without brackets: a property, a constant, a variable
    fn plain(&mut self, f: &mut F, at: (usize, usize, usize), stop: &str, arrow: bool, typedef: bool, type_word: bool) -> bool {
        let (start, m, j) = at;
        let (c, cs) = (matches!(self.l, C | Cpp), self.l == Cs);
        let has = |p: &Self, w: &str| (start..m).any(|k| p.w(k) == w);
        let name = |p: &Self, mut k: usize| {
            while k > m && !p.id(k) {
                k = if p.w(k) == "]" && p.pair[k] < k { p.pair[k].saturating_sub(1) } else { k - 1 };
            }
            k
        };
        if j < m + 2 || is(self.w(m), &["event", "return", "else", "do", "try", "case", "throw", "goto", "delete"]) {
            return true;
        }
        if cs && (stop == "{" || arrow) {
            // int Count { get; set; } = 1;  this[int i]
            let this = self.w(j - 1) == "]" && self.pair[j - 1] < j && self.prev(self.pair[j - 1]) == "this";
            let n = if this { self.pair[j - 1] - 1 } else { name(self, j - 1) };
            if stop == "{" && self.w(f.i) == "=" {
                f.i = (self.semicolon(f.i, f.end) + 1).min(f.end);
            }
            if n > m {
                self.add("property", n, start, j, f.i - 1, f.up);
            }
            return true;
        }
        if typedef {
            if stop == ";" {
                self.add("type", name(self, j - 1), start, j, j, f.up);
            }
            return true;
        }
        let constant = !c && f.ctx == Ctx::Class && stop == "=" && (has(self, "const") || (has(self, "static") && (has(self, "final") || has(self, "readonly"))));
        let global = c && f.top && !has(self, "extern") && !(type_word && stop == ";" && j <= m + 2);
        if constant || global {
            // (Map<String, Integer> TABLE = ...)
            let mut first = m;
            while first < j && self.w(first) != "," {
                first = self.over(first, j);
            }
            let n = name(self, first - 1);
            if stop == "{" {
                f.i = (self.semicolon(f.i, f.end) + 1).min(f.end);
            }
            if n > m {
                self.add(if constant { "const" } else { "variable" }, n, start, j, f.i - 1, f.up);
            }
        }
        true
    }
    /// Java: past @Name(...)
    fn note(&self, i: usize, end: usize) -> usize {
        let mut j = i + 2;
        while self.w(j) == "." && self.id(j + 1) {
            j += 2;
        }
        if self.w(j) == "(" { self.after(j, end) } else { j }
    }

    // ------------------------------------------------------------ by the space in front: Python, GDScript

    /// Python: no variable of the file has this name yet
    fn new(&self, k: usize, had: &mut std::collections::HashSet<String>) -> bool {
        had.insert(self.w(k).to_string())
    }
    /// where a value that goes over many lines begins (it is not part of the first line)
    fn first_line(&self, from: usize, to: usize) -> usize {
        (from..to).find(|k| self.last_line(if self.opener(*k) { self.close(*k, to) } else { *k }) > self.t[*k].line).unwrap_or(to)
    }
    fn by_indent(&mut self) {
        let py = self.l == Python;
        // (how far in, the definition)
        let mut open: Vec<(usize, usize)> = vec![];
        let (mut i, mut col, n) = (0, 0, self.t.len());
        let mut had = std::collections::HashSet::new();
        while i < n {
            // one statement: up to the next word that begins a line outside of brackets, or a ; (not in `if x: a; b`)
            let block = is(self.w(i), &["def", "class", "if", "elif", "else", "for", "while", "with", "try", "except", "finally", "async"]) || (is(self.w(i), &["match", "case", "func", "static"]) && !is(self.w(i + 1), &["=", ",", ".", ":", ";", ")"]));
            let mut e = self.after(i, n);
            while e < n && !self.t[e].nl && (block || self.w(e) != ";") {
                e = self.after(e, n);
            }
            let next = e + (self.w(e) == ";") as usize;
            // (what comes after a ; stands as far in as what is before it)
            if self.t[i].nl || i == 0 {
                let a = self.t[i].a;
                let line = self.s[..a].rfind('\n').map_or(0, |x| x + 1);
                col = self.s[line..a].bytes().fold(0, |col, c| if c == b'\t' { (col / 8 + 1) * 8 } else { col + 1 });
            }
            while let Some((_, d)) = open.last().copied().filter(|o| o.0 >= col) {
                self.d[d].end = self.last_line(i - 1).max(self.d[d].line);
                open.pop();
            }
            let up = open.last().map(|o| o.1);
            let inside = up.is_some_and(|u| is(self.d[u].kind, &["def", "func", "var"]));
            let mut j = i;
            // @export var x, static func x, onready var x, async def x
            while !py && self.w(j) == "@" && j < e {
                j = if self.w(j + 2) == "(" { self.after(j + 2, n) } else { j + 2 };
            }
            while !py && is(self.w(j), &["static", "remote", "master", "puppet", "onready", "export"]) {
                j = if self.w(j + 1) == "(" { self.after(j + 1, n) } else { j + 1 };
            }
            j += (py && self.w(j) == "async") as usize;
            // (what it is, its name, the end of its first line of code, does something stand in it)
            let found = match if j < e { self.w(j) } else { "" } {
                w @ ("def" | "func" | "class") if self.id(j + 1) && (py || w != "def") => {
                    let mut c = j + 2;
                    while c < e && self.w(c) != ":" {
                        c = self.after(c, e);
                    }
                    Some((kind_of(w, &["def", "func", "class"]), j + 1, c, true))
                }
                w @ ("class_name" | "signal" | "enum" | "const" | "var") if !py && self.id(j + 1) && !inside => {
                    let to = (j + 2..e).find(|k| self.w(*k) == "{").unwrap_or(e);
                    Some((kind_of(w, &["class_name", "signal", "enum", "const", "var"]), j + 1, to, self.w(e - 1) == ":"))
                }
                "type" if py && self.id(j + 1) && is(self.w(j + 2), &["=", "["]) => Some(("type", j + 1, e, false)),
                w if py && col == 0 && self.id(i) && self.w(i + 1) == ":" && !is(w, &["else", "try", "finally", "except", "lambda"]) => self.new(i, &mut had).then_some(("variable", i, e, false)),
                _ if py && col == 0 && !block => {
                    // a = b = 1, c, d = 1, 2, (e, f) = ...: every name, where it gets its value first
                    let (mut from, mut names) = (i, vec![]);
                    while let Some(k) = (from..e).find(|k| self.w(*k) == "=" || !(self.id(*k) || is(self.w(*k), &[",", "(", ")", "*", "[", "]"]))) {
                        if self.w(k) != "=" || self.two(k, "==") || (from..k).any(|x| (self.id(x) && is(self.w(x + 1), &["(", "["])) || (self.opener(x) && self.pair[x] > k)) {
                            break;
                        }
                        names.extend((from..k).filter(|x| self.id(*x)));
                        from = k + 1;
                    }
                    for k in names {
                        if self.new(k, &mut had) {
                            let to = self.first_line(from, e);
                            self.add("variable", k, i, to, e - 1, up);
                        }
                    }
                    None
                }
                _ => None,
            };
            if let Some((kind, name, to, opens)) = found {
                // (a value over many lines is not part of its first line)
                let to = if opens { to } else { self.first_line(name + 1, to) };
                let d = self.add(kind, name, i, to, e - 1, up);
                if opens {
                    open.push((col, d));
                }
            }
            i = next;
        }
        for (_, d) in open {
            self.d[d].end = self.last_line(n - 1).max(self.d[d].line);
        }
    }

    // ------------------------------------------------------------ with "end": Ruby, Lua

    /// Ruby: the word after a statement that goes on from `e`
    fn ruby_end(&self, mut e: usize) -> usize {
        let n = self.t.len();
        while e < n && !(self.nl(e) && !is(self.prev(e), &["=", ",", "+", "|", "&", ".", "\\"]) && self.w(e) != ".") {
            e = self.after(e, n);
        }
        e
    }
    fn ruby(&mut self) {
        let n = self.t.len();
        let mut open: Vec<Option<usize>> = vec![];
        let mut up: Vec<usize> = vec![];
        let (mut i, mut loops) = (0, false);
        // Point = Struct.new(:x) do ... end
        let mut value_of = None::<(usize, usize)>;
        while i < n {
            let p = self.prev(i);
            // (`x if y`: something stands before it)
            let value = i > 0 && !self.nl(i) && (matches!(self.t[i - 1].k, K::Num | K::Str) || is(p, &[")", "]", "}"]) || (self.id(i - 1) && !is(p, &["then", "do", "else", "begin", "ensure", "return", "and", "or", "not", "when", "in"])));
            if self.nl(i) || p == ";" {
                loops = false;
            }
            // :end, x.end and end: are names
            let symbol = i > 0 && self.adj(i - 1) && ((p == ":" && !self.two_before(i, "::")) || p == ".") || (self.w(i + 1) == ":" && self.adj(i) && self.w(i + 2) != ":");
            if !self.id(i) || symbol {
                i += 1;
                continue;
            }
            let at = up.last().copied();
            let inside = at.is_some_and(|u| self.d[u].kind == "def");
            match self.w(i) {
                "class" if self.w(i + 1) == "<" && self.w(i + 2) == "<" => {
                    open.push(None);
                    i += 3;
                }
                w @ ("class" | "module") if self.id(i + 1) => {
                    let kind = kind_of(w, &["class", "module"]);
                    let mut k = i + 1;
                    while self.two(k + 1, "::") && self.id(k + 3) {
                        k += 3;
                    }
                    let e = (k + 1..n.min(k + 200)).find(|e| self.nl(*e) || self.w(*e) == ";").unwrap_or(n.min(k + 200));
                    let owner = (i + 1..k).step_by(3).map(|x| self.w(x)).collect::<Vec<_>>().join("::");
                    let d = self.add(kind, k, i, e, e - 1, at);
                    self.d[d].owner = owner;
                    open.push(Some(d));
                    up.push(d);
                    i = k;
                }
                "def" if i + 1 < n => {
                    let own = self.w(i + 2) == "." && self.id(i + 1);
                    let (owner, k) = if own { (self.w(i + 1).to_string(), i + 3) } else { (String::new(), i + 1) };
                    if k >= n {
                        break;
                    }
                    // def ==(o), def [](i), def x=(v)
                    let mut e = k + 1;
                    if !self.id(k) {
                        while e < n && self.adj(e - 1) && self.t[e].k == K::P && self.w(e) != "(" {
                            e += 1;
                        }
                    } else if self.w(e) == "=" && self.adj(k) && self.w(e + 1) == "(" && self.adj(e) {
                        e += 1;
                    }
                    let name = self.s[self.t[k].a..self.t[e - 1].b].to_string();
                    let mut h = if self.w(e) == "(" { self.after(e, n) } else { e };
                    // def x = 1
                    let short = self.w(h) == "=" && !self.nl(h);
                    while h < n && !short && !self.nl(h) && self.w(h) != ";" {
                        h = self.after(h, n);
                    }
                    let d = self.add("def", k, i, h, h - 1, at);
                    (self.d[d].name, self.d[d].owner) = (name, owner);
                    if short {
                        h = self.ruby_end(h);
                        self.d[d].end = self.last_line(h - 1);
                    } else {
                        open.push(Some(d));
                        up.push(d);
                    }
                    i = h.max(e);
                    continue;
                }
                "begin" | "case" => open.push(None),
                "do" if loops => loops = false,
                "do" => {
                    let d = value_of.take().filter(|v| i < v.1).map(|v| v.0);
                    open.push(d);
                    up.extend(d);
                }
                "if" | "unless" if !value => open.push(None),
                "while" | "until" | "for" if !value => {
                    open.push(None);
                    loops = true;
                }
                "end" => {
                    if let Some(Some(d)) = open.pop() {
                        self.d[d].end = self.t[i].line;
                        up.pop();
                    }
                }
                "attr_accessor" | "attr_reader" | "attr_writer" if !inside => {
                    let mut k = i + 1 + (self.w(i + 1) == "(") as usize;
                    while self.w(k) == ":" && self.id(k + 1) {
                        self.add("attribute", k + 1, i, k + 2, k + 1, at);
                        k += 2 + (self.w(k + 2) == ",") as usize;
                    }
                }
                "define_method" | "alias_method" if !inside => {
                    let k = i + 1 + (self.w(i + 1) == "(") as usize;
                    if self.w(k) == ":" && self.id(k + 1) {
                        self.add("def", k + 1, i, k + 2, k + 1, at);
                    }
                }
                w if w.starts_with(char::is_uppercase) && self.nl(i) && !inside && self.w(i + 1) == "=" && !["==", "=~", "=>"].iter().any(|x| self.two(i + 1, x)) => {
                    let e = self.ruby_end(i + 2);
                    let to = (i + 2..e).find(|k| self.opener(*k)).unwrap_or(e);
                    let d = self.add("const", i, i, to, e - 1, at);
                    value_of = Some((d, e));
                }
                _ => {}
            }
            i += 1;
        }
    }

    fn lua(&mut self) {
        let n = self.t.len();
        let mut open: Vec<Option<usize>> = vec![];
        let mut up: Vec<usize> = vec![];
        for i in 0..n {
            if !self.id(i) || is(self.prev(i), &[".", ":"]) {
                continue;
            }
            let at = up.last().copied();
            match self.w(i) {
                "function" => {
                    // function a.b:c(   local x = function(   x = function(
                    let (mut first, mut name) = (i + 1, None);
                    if self.id(i + 1) {
                        let mut k = i + 1;
                        while is(self.w(k + 1), &[".", ":"]) && self.id(k + 2) {
                            k += 2;
                        }
                        name = Some(k);
                    } else if self.prev(i) == "=" && i > 1 && self.id(i - 2) {
                        first = i - 2;
                        while first > 1 && is(self.w(first - 1), &[".", ":"]) && self.id(first - 2) {
                            first -= 2;
                        }
                        name = Some(i - 2);
                    }
                    let from = if first > i { i } else { first };
                    let from = from - (self.prev(from) == "local") as usize;
                    let p = (i + 1..n.min(i + 40)).find(|k| self.w(*k) == "(").unwrap_or(i);
                    let d = name.map(|k| {
                        let owner = (first..k).step_by(2).map(|x| self.w(x)).collect::<Vec<_>>().join(".");
                        let d = self.add("function", k, from, self.after(p, n), i, at);
                        self.d[d].owner = owner;
                        d
                    });
                    open.push(d);
                    up.extend(d);
                }
                "do" | "if" | "repeat" => open.push(None),
                "end" | "until" => {
                    if let Some(Some(d)) = open.pop() {
                        self.d[d].end = self.t[i].line;
                        up.pop();
                    }
                }
                "local" if open.is_empty() && self.id(i + 1) && self.w(i + 1) != "function" && !(self.w(i + 2) == "=" && self.w(i + 3) == "function") => {
                    let mut e = i + 2;
                    while e < n && !self.nl(e) {
                        e = self.after(e, n);
                    }
                    let to = (i + 2..e).find(|k| self.opener(*k)).unwrap_or(e);
                    self.add("local", i + 1, i, to, e - 1, None);
                }
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------ SQL

    fn sql(&mut self) {
        const KINDS: [&str; 15] = ["table", "view", "index", "trigger", "function", "procedure", "type", "schema", "sequence", "domain", "database", "role", "user", "extension", "policy"];
        let n = self.t.len();
        let low = |p: &Self, i: usize| p.w(i).to_ascii_lowercase();
        let mut i = 0;
        while i < n {
            if low(self, i) != "create" || !(self.nl(i) || self.prev(i) == ";") {
                i += 1;
                continue;
            }
            let Some(mut k) = (i + 1..n.min(i + 14)).take_while(|k| self.w(*k) != ";").find(|k| KINDS.contains(&low(self, *k).as_str())) else {
                i += 1;
                continue;
            };
            let kind = kind_of(&low(self, k), &KINDS);
            k += 1;
            while is(&low(self, k), &["if", "not", "exists", "concurrently"]) {
                k += 1;
            }
            if !self.id(k) || (kind == "index" && low(self, k) == "on") {
                i = k;
                continue;
            }
            let first = k;
            while self.w(k + 1) == "." && self.id(k + 2) {
                k += 2;
            }
            // to its ; past the statements between BEGIN and END
            let program = is(kind, &["trigger", "function", "procedure"]);
            let (mut e, mut deep) = (k + 1, 0);
            while e < n {
                match low(self, e).as_str() {
                    ";" if deep == 0 => break,
                    "begin" | "case" if program => deep += 1,
                    "end" if program && deep > 0 && !is(&low(self, e + 1), &["if", "loop", "while", "repeat", "for"]) => {
                        deep -= 1;
                        e += (low(self, e + 1) == "case") as usize;
                    }
                    "go" if self.nl(e) && self.nl(e + 1) => break,
                    "create" if self.nl(e) && !program => break,
                    _ => {}
                }
                e = self.after(e, n);
            }
            let to = (k + 1..e).find(|x| self.w(*x) == "(" || is(&low(self, *x), &["as", "begin"]) || self.t[*x].k == K::Str).unwrap_or(e);
            let to = if program && self.w(to) == "(" { self.after(to, n) } else { to };
            let owner = (first..k).step_by(2).map(|x| self.w(x)).collect::<Vec<_>>().join(".");
            let d = self.add(kind, k, i, to, if self.w(e) == ";" { e } else { e - 1 }, None);
            self.d[d].owner = owner;
            i = e.max(k + 1);
        }
    }
}

// ---------------------------------------------------------------- styles

/// the rules of a style sheet, its variables, animations and mixins
fn css(s: &str) -> Vec<Def> {
    let b = s.as_bytes();
    let mut d: Vec<Def> = vec![];
    // (for each open bracket the definition that it belongs to)
    let (mut open, mut ups): (Vec<Option<usize>>, Vec<usize>) = (vec![], vec![]);
    // where the words before a { or ; begin, and in which line
    let mut from = None::<(usize, u32)>;
    let (mut i, mut line, mut paren) = (0, 1u32, 0u32);
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let e = s[i + 2..].find("*/").map_or(b.len(), |n| i + n + 4);
            line += b[i..e].iter().filter(|c| **c == b'\n').count() as u32;
            i = e;
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'/') && paren == 0 && (i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'\n' | b';' | b'{' | b'}')) {
            i = s[i..].find('\n').map_or(b.len(), |n| i + n);
            continue;
        }
        let up = ups.last().copied();
        match c {
            b'\n' => line += 1,
            b'"' | b'\'' => {
                from.get_or_insert((i, line));
                i += 1;
                while i < b.len() && b[i] != c && b[i] != b'\n' {
                    i += 1 + (b[i] == b'\\') as usize;
                }
                line += (b.get(i) == Some(&b'\n')) as u32;
            }
            // #{$x} is a value inside of a name
            b'#' if b.get(i + 1) == Some(&b'{') => {
                from.get_or_insert((i, line));
                i = b[i..].iter().position(|c| matches!(c, b'}' | b'\n')).map_or(b.len(), |n| i + n - (b[i + n] == b'\n') as usize);
            }
            b'{' => {
                let (a, first) = from.take().unwrap_or((i, line));
                let head = s.get(a..i).unwrap_or("").trim_end();
                let mut text = String::new();
                for (k, part) in head.split("/*").enumerate() {
                    text += if k == 0 { part } else { part.split_once("*/").map_or("", |p| p.1) };
                    text.push(' ');
                }
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let at = text.strip_prefix('@').map(|t| t.split_once([' ', '(']).unwrap_or((t, "")));
                let (kind, name) = match at {
                    Some((w, r)) if w.ends_with("keyframes") => ("animation", r.trim().to_string()),
                    Some(("mixin" | "function", r)) => ("mixin", r.split('(').next().unwrap_or("").trim().to_string()),
                    Some(_) => ("at-rule", text.clone()),
                    None => ("rule", text.clone()),
                };
                // (the steps of an animation are no rules)
                let step = up.is_some_and(|u| d[u].kind == "animation");
                open.push((!text.is_empty() && !step).then_some(d.len()));
                ups.extend(open.last().copied().flatten());
                if !text.is_empty() && !step {
                    d.push(Def { kind, name, owner: String::new(), line: first, end: first, at: (a, a + head.len()), head: (a, a + head.len()), up });
                }
            }
            b';' if paren > 0 => {}
            b'}' | b';' => {
                paren = 0;
                if let Some((a, first)) = from.take() {
                    let name = s.get(a..i).and_then(|t| t.split_once(':')).map_or("", |t| t.0.trim_end());
                    if name.starts_with("--") || name.starts_with('$') || (name.starts_with('@') && !name.contains(' ')) {
                        d.push(Def { kind: "variable", name: name.into(), owner: String::new(), line: first, end: line, at: (a, a + name.len()), head: (a, i), up });
                    }
                }
                if c == b'}' {
                    if let Some(x) = open.pop().flatten() {
                        d[x].end = line;
                        ups.pop();
                    }
                }
            }
            c if c.is_ascii_whitespace() => {}
            _ => {
                from.get_or_insert((i, line));
                paren = if c == b'(' { paren + 1 } else if c == b')' { paren.saturating_sub(1) } else { paren };
            }
        }
        i += 1;
    }
    d
}

/// a page: its scripts as TypeScript (which reads JavaScript too), its styles as CSS, everything else blank
fn page(s: &str) -> Parsed {
    let low = s.to_ascii_lowercase();
    let part = |tag: &str| {
        let mut out: Vec<u8> = s.bytes().map(|c| if c == b'\n' { c } else { b' ' }).collect();
        let (a, z) = (format!("<{}", tag), format!("</{}", tag));
        let mut at = 0;
        while let Some(o) = low[at..].find(&a).map(|n| at + n) {
            let Some(b) = low[o..].find('>').map(|n| o + n + 1) else { break };
            let e = low[b..].find(&z).map_or(s.len(), |n| b + n);
            // (a script of another type holds data)
            if !(tag == "script" && low[o..b].contains("json")) {
                out[b..e].copy_from_slice(&s.as_bytes()[b..e]);
            }
            at = e;
        }
        String::from_utf8(out).unwrap_or_default()
    };
    let mut p = parse(&part("script"), Ts);
    let n = p.defs.len();
    p.defs.extend(css(&part("style")).into_iter().map(|d| Def { up: d.up.map(|u| u + n), ..d }));
    p.lang = Page;
    p
}
