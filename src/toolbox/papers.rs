// The words in a document, page by page: Word, Excel, PowerPoint, OpenDocument, e-books, RTF and saved mail. (PDF, pictures and
// recordings need more than this: docs.rs.) Everything is read in this program, without a graphics card and without a word
// leaving this PC. The files are hostile until shown otherwise: unpacking is counted (zip.rs), nothing a file defines for
// itself is followed (xml.rs), and a text has at most MOST letters.
use super::xml::{Small, Step, Tag, bracket, html, plain, steps, tidy};
use super::zip::Zip;
use crate::attach::decode;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// one page each: its name ("page 3", "sheet Prices", "slide 2", "" for a text without pages) and the words on it
pub type Pages = Vec<(String, String)>;
/// the most text that is taken out of one file, in bytes
pub const MOST: usize = 30 << 20;
/// the most rows of a sheet (Excel's own limit)
const ROWS: usize = 1_048_576;

#[derive(Default)]
pub struct Paper {
    /// "Word file"
    pub kind: &'static str,
    /// what its pages are called: "page", "sheet", "slide", "chapter", "" for a text without pages
    pub unit: &'static str,
    pub pages: Pages,
    /// what the reader should know: cut short, page numbers that are only about right
    pub notes: Vec<String>,
}

/// a document's words, or None when it is none of these. `head`: its first bytes
pub fn read(p: &Path, head: &[u8]) -> Option<Result<Paper, String>> {
    let ext = super::ending(p);
    if head.starts_with(b"PK\x03\x04") {
        let z = match Zip::open(p) {
            Ok(z) => z,
            Err(e) => return Some(Err(e)),
        };
        let of = z.text("mimetype");
        let r = if z.has("xl/workbook.bin") {
            Err("it is a binary workbook (.xlsb), which cannot be read here. Saved again as .xlsx it can be".into())
        } else if z.names().any(|n| n.starts_with("word/document")) {
            word(&z)
        } else if z.names().any(|n| n.starts_with("xl/")) {
            excel(&z)
        } else if z.names().any(|n| n.starts_with("ppt/")) {
            slides(&z)
        } else if of.contains("opendocument") {
            open_document(&z, &of)
        } else if z.has("META-INF/container.xml") {
            book(&z)
        } else {
            return None;
        };
        return Some(r.and_then(|mut r| {
            let none = r.pages.iter().all(|p| p.1.is_empty());
            if none && z.locked() {
                return Err("it is locked with a password".into());
            }
            if none && z.damaged.get() {
                return Err("it is damaged".into());
            }
            // (a page that was pasted in as a picture has no words here)
            let count = |l: &[&str]| z.names().filter(|n| l.iter().any(|d| n.starts_with(d))).count();
            let l: Vec<String> = [(count(&["word/media/", "xl/media/", "ppt/media/", "Pictures/"]), "picture"), (count(&["word/charts/chart", "xl/charts/chart", "ppt/charts/chart"]), "chart")].iter().filter(|x| x.0 > 0).map(|(n, w)| format!("{} {}{}", crate::util::group(*n as u64), w, if *n == 1 { "" } else { "s" })).collect();
            if !l.is_empty() {
                r.notes.push(format!("Not read here: {} in it.", l.join(" and ")));
            }
            if z.cut.get() {
                r.notes.insert(0, "The file is very large when unpacked; only its first part was read.".into());
            }
            if z.damaged.get() {
                r.notes.insert(0, "This file is damaged: some of it is missing here, or wrong.".into());
            }
            Ok(r)
        }));
    }
    if head.starts_with(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]) {
        return Some(Err(old(p, &ext)));
    }
    if head.starts_with(b"{\\rtf") {
        return Some(most_of(p).map(|(b, cut)| {
            let (t, notes) = rtf(&b);
            Paper { kind: "RTF file", pages: vec![(String::new(), t)], notes: cut.into_iter().chain(notes).collect(), ..Default::default() }
        }));
    }
    if ext == "eml" && !head.contains(&0) {
        return Some(most_of(p).map(|(b, cut)| Paper { kind: "saved mail", pages: vec![(String::new(), mail(&b))], notes: cut, ..Default::default() }));
    }
    None
}
fn most_of(p: &Path) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut b = vec![];
    let mut f = std::io::Read::take(super::opened::open(p).map_err(|e| e.to_string())?, 2 * MOST as u64 + 1);
    std::io::Read::read_to_end(&mut f, &mut b).map_err(|e| e.to_string())?;
    let cut = b.len() > 2 * MOST;
    b.truncate(2 * MOST);
    Ok((b, if cut { vec!["The file is very large; only its first part was read.".into()] } else { vec![] }))
}
/// the files of the time before 2007, and locked ones, which look like them from outside
fn old(p: &Path, ext: &str) -> String {
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let b = most_of(p).map(|b| b.0).unwrap_or_default();
    let has = |s: &str| { let w = wide(s); b.windows(w.len()).any(|x| x == w) };
    if has("EncryptedPackage") {
        return "it is locked with a password".into();
    }
    match ext {
        "msg" => "it is a mail in Outlook's own format, which cannot be read here. Saved again as .eml it can be".into(),
        _ => "it is in the format Office used before 2007, which cannot be read here. Saved again as .docx, .xlsx or .pptx it can be".into(),
    }
}

/// a text that stops growing at MOST
#[derive(Default)]
struct Out {
    t: String,
    full: bool,
    small: Small,
    /// the words that come now are hidden in the program they were written with
    hide: bool,
    hiding: bool,
    hidden: bool,
    /// the notes at the foot and at the end that the text names, in its order: that is their number on the page
    named: [Vec<String>; 2],
}
impl Out {
    fn add(&mut self, s: &str) {
        let room = MOST - self.t.len().min(MOST);
        self.full |= s.len() > room;
        self.t.push_str(&s[..s.floor_char_boundary(room)]);
    }
    /// words as they are set: raised ones get their sign, and hidden ones are told to be hidden
    fn say(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        if self.hide && !self.hiding {
            self.add("[hidden: ");
            (self.hiding, self.hidden) = (true, true);
        } else if !self.hide {
            self.shown();
        }
        let sign = self.small.sign(&self.t, s);
        self.add(sign);
        self.add(s);
    }
    /// what was hidden ends here
    fn shown(&mut self) {
        if std::mem::take(&mut self.hiding) {
            self.add("]");
        }
    }
    /// the words from `at` on, taken out again
    fn since(&mut self, at: usize) -> String {
        let t = self.t[at.min(self.t.len())..].trim().to_string();
        self.t.truncate(at);
        t
    }
}
const HIDDEN: &str = "Some of its words are hidden where it is normally read; here they stand as [hidden: ...].";

// ------------------------------------------------------------------------------------------------ Word, PowerPoint

/// a formula of Word's: fractions, powers and roots stand one above the other there, and on one line here
#[derive(Default)]
struct Formula<'a> {
    deep: usize,
    /// its open pieces: what each is, where its words begin, the brackets around it
    open: Vec<(&'a str, usize, String, String)>,
}
impl<'a> Formula<'a> {
    fn open(&mut self, o: &mut String, g: &Tag<'a>) {
        let val = || g.get("m:val").unwrap_or_default();
        match g.name {
            // (2 and a half: 2 1/2)
            "f" if o.ends_with(|c: char| c.is_alphanumeric()) => o.push(' '),
            "rad" => o.push('\u{221a}'),
            "begChr" => if let Some(d) = self.open.iter_mut().rfind(|x| x.0 == "d") { d.2 = val() },
            "endChr" => if let Some(d) = self.open.iter_mut().rfind(|x| x.0 == "d") { d.3 = val() },
            _ => {}
        }
        if !g.empty && self.open.len() < 1_000 && ["num", "den", "sup", "sub", "deg", "mr", "rad", "d"].contains(&g.name) {
            self.open.push((g.name, o.len(), "(".into(), ")".into()));
        }
    }
    fn close(&mut self, o: &mut String, n: &str) {
        match n {
            "e" if self.open.last().is_some_and(|x| x.0 == "mr") => o.push(' '),
            "fName" => o.push(' '),
            _ => {}
        }
        let Some(i) = self.open.iter().rposition(|x| x.0 == n) else { return };
        let (_, at, a, b) = self.open.swap_remove(i);
        self.open.truncate(i);
        let at = at.min(o.len());
        let none = o[at..].trim().is_empty();
        match n {
            "num" | "den" => {
                bracket(o, at);
                if n == "num" { o.push('/') }
            }
            "sup" | "sub" if !none => {
                bracket(o, at);
                o.insert(at, if n == "sup" { '^' } else { '_' });
            }
            "deg" => {
                if !none {
                    o.insert(at, '[');
                    o.push(']');
                }
                let l = o.len();
                if let Some(r) = self.open.iter_mut().rfind(|x| x.0 == "rad") { r.1 = l }
            }
            "d" | "rad" => {
                o.insert_str(at, &a);
                o.push_str(&b);
            }
            "mr" => o.push_str("; "),
            _ => {}
        }
    }
}
/// letters of the fonts that hold signs and no letters: Symbol, Wingdings
fn sign(font: &str, code: &str) -> char {
    let c = u32::from_str_radix(code, 16).unwrap_or(0) & 0xff;
    let l: &[(u32, char)] = match font.to_lowercase().as_str() {
        "symbol" => &[(0x2d, '\u{2212}'), (0x2b, '+'), (0x3d, '='), (0xb1, '\u{b1}'), (0xb4, '\u{d7}'), (0xb8, '\u{f7}'), (0xa3, '\u{2264}'), (0xb3, '\u{2265}'), (0xb9, '\u{2260}'), (0xbb, '\u{2248}'), (0xb0, '\u{b0}'), (0x6d, '\u{3bc}'), (0x25, '%'), (0xb7, '\u{2022}'), (0xae, '\u{2192}'), (0x44, '\u{394}'), (0x53, '\u{3a3}')],
        "wingdings" => &[(0xfe, '\u{2611}'), (0xfd, '\u{2612}'), (0xa8, '\u{2610}'), (0x6f, '\u{2610}'), (0xfc, '\u{2713}'), (0xfb, '\u{2717}'), (0xe0, '\u{2192}')],
        _ => &[],
    };
    l.iter().find(|x| x.0 == c).map_or('\u{fffd}', |x| x.1)
}
/// for a style of letters: is it raised (1) or lowered (-1), and is it hidden
/// of each style: set small above or below the line, hidden, a heading
type Styles = HashMap<String, (i8, bool, bool)>;
fn level(v: Option<String>) -> i8 {
    match v.as_deref() {
        Some("superscript") => 1,
        Some("subscript") => -1,
        _ => 0,
    }
}
fn is_on(g: &Tag) -> bool {
    !g.get("w:val").is_some_and(|v| ["0", "false", "off"].contains(&v.as_str()))
}
fn heads(name: &str) -> bool {
    name.to_lowercase().starts_with("heading") || name.eq_ignore_ascii_case("title")
}
fn styles(x: &str) -> Styles {
    let (mut m, mut id) = (Styles::new(), String::new());
    for s in steps(x) {
        let Step::Open(g) = s else { continue };
        match g.name {
            "style" => id = g.get("w:styleId").unwrap_or_default(),
            "vertAlign" => m.entry(id.clone()).or_default().0 = level(g.get("w:val")),
            "vanish" => m.entry(id.clone()).or_default().1 = is_on(&g),
            // (its number is in the language of the Word that made it, berschrift1; the name and the level are not)
            "name" if g.get("w:val").is_some_and(|v| heads(&v)) => m.entry(id.clone()).or_default().2 = true,
            "outlineLvl" if g.get("w:val").is_some_and(|v| v.parse::<u8>().is_ok_and(|n| n < 9)) => m.entry(id.clone()).or_default().2 = true,
            _ => {}
        }
    }
    m
}
/// the words of a Word or PowerPoint part, a line for each paragraph and each row of a table, where every cell has its column. `page`
/// is told where a new page begins
fn flow(x: &str, styles: &Styles, mut page: impl FnMut(&mut Out, bool)) -> Out {
    let mut o = Out::default();
    let (mut on, mut run, mut later) = (false, 0usize, [false; 2]);
    // what is left out with all that is in it
    let mut skip: Option<(&str, usize)> = None;
    // each open cell: where its words begin, and how many columns it takes
    let mut cells: Vec<(usize, usize)> = vec![];
    let mut formula = Formula::default();
    for s in steps(x) {
        if o.full {
            break;
        }
        if let Some((n, deep)) = skip {
            let deep = match &s {
                Step::Open(g) if g.name == n && !g.empty => deep + 1,
                Step::Close(c) if *c == n => deep - 1,
                _ => deep,
            };
            skip = (deep > 0).then_some((n, deep));
            continue;
        }
        if formula.deep > 0 {
            match &s {
                Step::Open(g) => formula.open(&mut o.t, g),
                Step::Close(n) => formula.close(&mut o.t, n),
                _ => {}
            }
        }
        match s {
            // (the same words once more, for old programs; what was moved away and stands elsewhere; the number of a slide)
            Step::Open(g) if !g.empty && (["Fallback", "moveFrom"].contains(&g.name) || g.name == "fld" && g.get("type").as_deref() == Some("slidenum")) => skip = Some((g.name, 1)),
            Step::Open(g) => match g.name {
                "t" => on = !g.empty,
                "r" | "fld" if !g.empty => {
                    run += 1;
                    (o.small.level, o.hide) = (0, false);
                }
                "rPr" if run > 0 => if let Some(b) = g.get("baseline").and_then(|b| b.trim_end_matches('%').parse::<f64>().ok()) { o.small.level = (b > 0.0) as i8 - (b < 0.0) as i8 },
                "vertAlign" if run > 0 => o.small.level = level(g.get("w:val")),
                "vanish" if run > 0 => o.hide = is_on(&g),
                "rStyle" if run > 0 => if let Some(s) = g.get("w:val").and_then(|v| styles.get(&v)) { (o.small.level, o.hide) = (s.0, s.1) },
                "tab" if run > 0 => o.add(if cells.is_empty() { "\t" } else { " " }),
                "br" | "cr" if g.get("w:type").as_deref() == Some("page") => if cells.is_empty() { page(&mut o, false) } else { later[0] = true },
                "lastRenderedPageBreak" => if cells.is_empty() { page(&mut o, true) } else { later[1] = true },
                "br" | "cr" => o.add(if cells.is_empty() { "\n" } else { " " }),
                "noBreakHyphen" => o.add("-"),
                "sym" => o.say(&sign(&g.get("w:font").unwrap_or_default(), &g.get("w:char").unwrap_or_default()).to_string()),
                // (a word that lies across the page: DRAFT)
                "textpath" => if let Some(t) = g.get("string") { o.say(&t); o.add("\n") },
                "footnoteReference" | "endnoteReference" => {
                    let end = g.name.starts_with('e');
                    let (l, id) = (&mut o.named[end as usize], g.get("w:id").unwrap_or_default());
                    let n = l.iter().position(|x| *x == id).unwrap_or_else(|| { l.push(id); l.len() - 1 }) + 1;
                    o.add(&format!("[{} {}]", if end { "endnote" } else { "note" }, n));
                }
                "pStyle" if cells.is_empty() && g.get("w:val").is_some_and(|v| heads(&v) || styles.get(&v).is_some_and(|s| s.2)) => o.add("# "),
                "tc" if !g.empty => cells.push((o.t.len(), 1)),
                "gridSpan" => if let (Some(c), Some(n)) = (cells.last_mut(), g.get("w:val").and_then(|v| v.parse::<usize>().ok())) { c.1 = n.clamp(1, 64) },
                "gridBefore" if cells.is_empty() => o.add(&"\t".repeat(g.get("w:val").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(64))),
                "oMath" if !g.empty => formula.deep += 1,
                _ => {}
            },
            Step::Close(n) => match n {
                "t" => on = false,
                "r" | "fld" => run = run.saturating_sub(1),
                "p" => {
                    o.shown();
                    o.add(if cells.is_empty() { "\n" } else { " " });
                }
                "tc" => if let Some((at, columns)) = cells.pop() {
                    let t = o.since(at);
                    o.add(&t);
                    // (a table in a cell: its cells side by side, its rows with a ; between them)
                    if cells.is_empty() { o.add(&"\t".repeat(columns)) } else { o.add(" ") }
                },
                "tr" if !cells.is_empty() => o.add("; "),
                "tr" => {
                    o.t.truncate(o.t.trim_end_matches([' ', '\t']).len());
                    o.add("\n");
                    for (i, l) in std::mem::take(&mut later).into_iter().enumerate() {
                        if l { page(&mut o, i == 1) }
                    }
                }
                "oMath" => {
                    formula.deep = formula.deep.saturating_sub(1);
                    formula.open.clear();
                }
                _ => {}
            },
            Step::Text(t) if on => o.say(&plain(t)),
            Step::Raw(t) if on => o.say(t),
            _ => {}
        }
    }
    o.shown();
    o
}
fn words(x: &str) -> String {
    tidy(&flow(x, &Styles::new(), |_, _| {}).t)
}
/// the words in the diagrams (SmartArt) a part points at, a line for each: they stand in a file of their own
fn diagrams(z: &Zip, part: &str) -> String {
    let mut l: Vec<String> = links(z, part).into_values().filter(|v| v.contains("diagrams/data")).collect();
    l.sort_by_key(|n| (n.len(), n.clone()));
    l.dedup();
    let l: Vec<String> = l.iter().take(50).map(|n| words(&z.text(n)).lines().map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" / ")).filter(|t| !t.is_empty()).map(|t| format!("In a diagram: {}\n", t)).collect();
    l.concat()
}
const COUNTED: &str = "It has lines that are numbered by the program itself (1., 2.3, a)). Those numbers are not in this text: a line that is meant by its number, as in 'see clause 4', has to be counted out or looked up on the page.";
/// does Word itself set a number before a paragraph? (a dot before it is none)
fn counted(z: &Zip, x: &str, styles: &str) -> bool {
    // which lists have numbers, at which depth
    let (mut kinds, mut of, mut at): (HashMap<String, [bool; 9]>, HashMap<String, String>, _) = (HashMap::new(), HashMap::new(), (String::new(), 0usize));
    let val = |g: &Tag| g.get("w:val").unwrap_or_default();
    let deep = |v: String| v.parse::<usize>().unwrap_or(0).min(8);
    for s in steps(&z.text("word/numbering.xml")) {
        let Step::Open(g) = s else { continue };
        match g.name {
            "abstractNum" => at.0 = g.get("w:abstractNumId").unwrap_or_default(),
            "lvl" => at.1 = deep(g.get("w:ilvl").unwrap_or_default()),
            "numFmt" => kinds.entry(at.0.clone()).or_default()[at.1] = !["bullet", "none"].contains(&val(&g).as_str()),
            "num" => at.0 = g.get("w:numId").unwrap_or_default(),
            "abstractNumId" => { of.insert(at.0.clone(), val(&g)); }
            _ => {}
        }
    }
    let list = |n: &str| of.get(n).and_then(|a| kinds.get(a));
    // the styles that bring a list along (numbered headings)
    let (mut with, mut id) = (HashSet::new(), String::new());
    for s in steps(styles) {
        match s {
            Step::Open(g) if g.name == "style" => id = g.get("w:styleId").unwrap_or_default(),
            Step::Open(g) if g.name == "numId" && list(&val(&g)).is_some_and(|k| k.contains(&true)) => { with.insert(id.clone()); }
            _ => {}
        }
    }
    let (mut level, mut num, mut style) = (0, None, String::new());
    for s in steps(x) {
        match s {
            Step::Open(g) => match g.name {
                "pPr" => (level, num, style) = (0, None, String::new()),
                "pStyle" => style = val(&g),
                "ilvl" => level = deep(val(&g)),
                "numId" => num = Some(val(&g)),
                _ => {}
            },
            Step::Close("pPr") => if match num.take() { Some(n) => list(&n).is_some_and(|k| k[level]), None => with.contains(&style) } { return true },
            _ => {}
        }
    }
    false
}
fn too_long(full: bool, notes: &mut Vec<String>) {
    if full {
        notes.push("It is very long; only its first part was read.".into());
    }
}
/// what stands at the top and the bottom of every page: told at once ("DRAFT, not valid"), and it can be found
fn edges(l: impl Iterator<Item = (bool, String)>, notes: &mut Vec<String>) -> String {
    let (mut more, mut seen) = (String::new(), HashSet::new());
    for (top, t) in l {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        // (a page number alone says nothing)
        if seen.len() < 20 && t.chars().any(char::is_alphabetic) && seen.insert(t.clone()) {
            more.push_str(&format!("{}: {}\n", if top { "Top of the page" } else { "Bottom of the page" }, t));
            if notes.len() < 6 {
                let s: String = t.chars().take(200).collect();
                notes.push(format!("At the {} of its pages stands: {}{}", if top { "top" } else { "bottom" }, s, if s.len() < t.len() { "..." } else { "" }));
            }
        }
    }
    more
}

fn word(z: &Zip) -> Result<Paper, String> {
    let main = if z.has("word/document.xml") { "word/document.xml".to_string() } else { z.names().find(|n| n.starts_with("word/document")).unwrap_or_default().to_string() };
    let x = z.text(&main);
    let look = z.text("word/styles.xml");
    let styles = styles(&look);
    // where Word saw a new page begin when it last saved the file; else only where the writer asked for one
    let seen = x.contains("lastRenderedPageBreak");
    let mut o = flow(&x, &styles, |o, by_word| if by_word == seen { o.add("\u{c}") });
    let mut notes = vec![];
    too_long(o.full, &mut notes);
    if o.hidden {
        notes.push(HIDDEN.into());
    }
    if counted(z, &x, &look) {
        notes.push(COUNTED.into());
    }
    o.t.truncate(o.t.trim_end_matches(['\n', '\u{c}', ' ']).len());
    let parts: Vec<&str> = o.t.split('\u{c}').collect();
    let paged = seen && parts.len() > 1;
    if paged {
        notes.push("The page numbers are those Word saw when the file was last saved.".into());
    }
    let mut pages: Pages = if paged { parts.iter().enumerate().map(|(i, t)| (format!("page {}", i + 1), tidy(t))).collect() } else { vec![(String::new(), tidy(&o.t.replace('\u{c}', "\n")))] };
    // what stands beside the text
    let mut l: Vec<&str> = z.names().filter(|n| (n.starts_with("word/header") || n.starts_with("word/footer")) && n.ends_with(".xml")).collect();
    l.sort_by_key(|n| (n.contains("footer"), n.len(), *n));
    let mut more = edges(l.into_iter().take(60).map(|n| (n.contains("header"), flow(&z.text(n), &styles, |_, _| {}).t)), &mut notes);
    more.push_str(&diagrams(z, &main));
    for (part, tag, what) in [("word/footnotes.xml", "footnote", "Note"), ("word/endnotes.xml", "endnote", "Endnote"), ("word/comments.xml", "comment", "Comment")] {
        for (id, who, t) in each(&z.text(part), tag) {
            let t = words(t);
            let id = match tag { "comment" => id, _ => o.named[(tag == "endnote") as usize].iter().position(|x| *x == id).map_or("without a place in the text".into(), |n| (n + 1).to_string()) };
            if !t.is_empty() {
                more.push_str(&format!("{} {}{}: {}\n", what, id, if who.is_empty() { String::new() } else { format!(" by {}", line(&who)) }, t.replace('\n', " ")));
            }
        }
    }
    if !more.is_empty() {
        if paged { pages.push(("notes".into(), more.trim_end().into())) } else { pages[0].1.push_str(&format!("\n\n{}", more.trim_end())) }
    }
    Ok(Paper { kind: "Word file", unit: if paged { "page" } else { "" }, pages, notes })
}
/// every <tag id= author=>...</tag>: its number, who wrote it, what is in it
fn each<'a>(x: &'a str, tag: &str) -> Vec<(String, String, &'a str)> {
    let mut out = vec![];
    let mut r = x;
    let close = format!("{}>", tag);
    // (they never hold one of their own kind)
    while let Some(i) = r.find(&format!(":{} ", tag)).filter(|_| out.len() < 10_000) {
        r = &r[r[..i].rfind('<').unwrap_or(i)..];
        let Some(Step::Open(g)) = steps(r).next() else { break };
        let end = r.find(&close).unwrap_or(r.len());
        out.push((g.get("w:id").unwrap_or_default(), g.get("w:author").unwrap_or_default(), &r[..end]));
        r = r.get(end + close.len()..).unwrap_or("");
    }
    out
}

/// what a part points at: number -> place
fn links(z: &Zip, part: &str) -> HashMap<String, String> {
    let (dir, name) = part.rsplit_once('/').unwrap_or(("", part));
    let mut m = HashMap::new();
    for s in steps(&z.text(&format!("{}/_rels/{}.rels", dir, name))) {
        if let Step::Open(g) = s && g.name == "Relationship" && let (Some(id), Some(to)) = (g.get("Id"), g.get("Target")) {
            m.insert(id, place(dir, &to));
        }
    }
    m
}
/// a place in the archive, seen from a folder in it
fn place(dir: &str, to: &str) -> String {
    let whole = if let Some(t) = to.strip_prefix('/') { t.to_string() } else { format!("{}/{}", dir, to) };
    let mut v: Vec<&str> = vec![];
    for s in whole.split('/') {
        match s {
            "" | "." => {}
            ".." => { v.pop(); }
            s => v.push(s),
        }
    }
    v.join("/")
}
/// parts by the number in their name: pre1.xml, pre2.xml, pre10.xml
fn numbered(z: &Zip, pre: &str) -> Vec<String> {
    let mut v: Vec<(u32, &str)> = z.names().filter_map(|n| Some((n.strip_prefix(pre)?.strip_suffix(".xml")?.parse().ok()?, n))).collect();
    v.sort();
    v.into_iter().map(|x| x.1.to_string()).collect()
}
fn slides(z: &Zip) -> Result<Paper, String> {
    let to = links(z, "ppt/presentation.xml");
    let mut l: Vec<String> = steps(&z.text("ppt/presentation.xml")).filter_map(|s| match s { Step::Open(g) if g.name == "sldId" => to.get(&g.get("r:id")?).cloned(), _ => None }).filter(|n| z.has(n)).collect();
    if l.is_empty() {
        l = numbered(z, "ppt/slides/slide");
    }
    let (mut pages, mut size, mut hidden, mut own) = (vec![], 0, vec![], false);
    for (i, n) in l.iter().enumerate().take_while(|(i, _)| *i < 5_000) {
        let x = z.text(n);
        if steps(&x).find_map(|s| match s { Step::Open(g) if g.name == "sld" => Some(g.get("show").is_some_and(|v| v == "0" || v == "false")), _ => None }) == Some(true) {
            hidden.push(i + 1);
        }
        own |= x.contains("<a:buAutoNum");
        let mut t = words(&x);
        let d = diagrams(z, n);
        if !d.is_empty() {
            t.push_str(&format!("{}{}", if t.is_empty() { "" } else { "\n" }, d.trim_end()));
        }
        if let Some(note) = links(z, n).values().find(|v| v.contains("notesSlide")) {
            let w = words(&z.text(note));
            if !w.is_empty() {
                t.push_str(&format!("\nSpeaker's notes: {}", w));
            }
        }
        size += t.len();
        pages.push((format!("slide {}", i + 1), t));
        if size > MOST {
            break;
        }
    }
    let mut notes = vec![];
    too_long(size > MOST, &mut notes);
    if own {
        notes.push(COUNTED.into());
    }
    if !hidden.is_empty() {
        notes.push(format!("Hidden, so not shown to an audience: slide {}.", ranges(&hidden, |n| n.to_string())));
    }
    if z.names().any(|n| n.starts_with("ppt/comments/")) {
        notes.push("It also has comments, which are not read here.".into());
    }
    Ok(Paper { kind: "PowerPoint file", unit: "slide", pages, notes })
}
/// 2, 5 to 9, 12
fn ranges(l: &[usize], name: impl Fn(usize) -> String) -> String {
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < l.len() {
        let mut k = i;
        while k + 1 < l.len() && l[k + 1] == l[k] + 1 {
            k += 1;
        }
        if out.len() == 12 {
            out.push("and more".into());
            break;
        }
        out.push(if k == i { name(l[i]) } else { format!("{} to {}", name(l[i]), name(l[k])) });
        i = k + 1;
    }
    out.join(", ")
}

// ------------------------------------------------------------------------------------------------ Excel

/// how a number is shown
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shown {
    Plain,
    Day,
    /// a time of the day; true: with parts of a second
    Time(bool),
    Both,
    Percent,
    /// how long something took: hours go on after 24
    Span(bool),
    /// with as many digits as this at least: 01067
    Zeros(usize),
}
/// from the way Excel writes it down: "yyyy\-mm\-dd", "0.00%", "[$-409]h:mm AM/PM", "[h]:mm"
fn shown(code: &str) -> Shown {
    let (mut s, mut span) = (String::new(), false);
    let mut it = code.split(';').next().unwrap_or("").chars();
    while let Some(c) = it.next() {
        match c {
            '"' => { it.by_ref().find(|c| *c == '"'); }
            '[' => {
                let l = it.by_ref().take_while(|c| *c != ']').collect::<String>().to_lowercase();
                span |= !l.is_empty() && ["h", "m", "s"].iter().any(|u| l.trim_matches(u.chars().next().unwrap_or(' ')).is_empty());
            }
            '\\' | '_' | '*' => { it.next(); }
            c => s.push(c.to_ascii_lowercase()),
        }
    }
    let parts = s.contains(".0");
    if span {
        return Shown::Span(parts);
    }
    if s.contains("general") {
        return Shown::Plain;
    }
    if s.len() > 1 && s.bytes().all(|b| b == b'0') {
        return Shown::Zeros(s.len());
    }
    let (time, day) = (s.contains(['h', 's']), s.contains(['y', 'd']));
    match (day || s.contains('m') && !time && !s.contains(['0', '#']), time) {
        (true, true) => Shown::Both,
        (true, _) => Shown::Day,
        (_, true) => Shown::Time(parts),
        _ if s.contains('%') => Shown::Percent,
        _ => Shown::Plain,
    }
}
/// a number as Excel shows it: 15 digits, so 0.3 and not 0.30000000000000004
fn number(v: &str) -> String {
    match v.parse::<f64>() {
        Ok(x) if x.is_finite() && v.len() > 15 => format!("{:.14e}", x).parse::<f64>().map(|x| x.to_string()).unwrap_or_else(|_| v.into()),
        _ => v.to_string(),
    }
}
/// a day (1 is 1 January 1900) and a time as 2026-03-01 14:30
fn day(v: f64, how: Shown, from_1904: bool) -> Option<String> {
    // seconds, and thousandths where they are shown
    let clock = |ms: i64, parts: bool| {
        let (h, m, s, ms) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
        let small = if parts && ms > 0 { format!(".{:03}", ms).trim_end_matches('0').to_string() } else { String::new() };
        if s == 0 && small.is_empty() { format!("{:02}:{:02}", h, m) } else { format!("{:02}:{:02}:{:02}{}", h, m, s, small) }
    };
    let round = |days: f64, parts: bool| if parts { (days * 86_400_000.0).round() as i64 } else { (days * 86_400.0).round() as i64 * 1000 };
    if let Shown::Span(parts) = how {
        let t = clock(round(v.abs(), parts), parts);
        return (v.abs() < 3_000_000.0).then(|| format!("{}{}", if v < 0.0 { "-" } else { "" }, if t.starts_with('0') { &t[1..] } else { &t }));
    }
    let v = if from_1904 { v + 1462.0 } else { v };
    if !(0.0..2_958_466.0).contains(&v) {
        return None;
    }
    let parts = matches!(how, Shown::Time(true));
    let mut ms = round(v.fract(), parts);
    let mut d = v.trunc() as i64;
    if ms >= 86_400_000 {
        ms = 0;
        d += 1;
    }
    let time = clock(ms, parts);
    // (as Excel shows it: the time alone, also where a day belongs to it)
    if matches!(how, Shown::Time(_)) {
        return Some(time);
    }
    // (Excel counts a 29 February 1900 that never was)
    let z = d - if d > 60 { 25_569 } else { 25_568 } + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    let date = format!("{:04}-{:02}-{:02}", y, m, doy - (153 * mp + 2) / 5 + 1);
    Some(if how == Shown::Both || ms != 0 { format!("{} {}", date, time) } else { date })
}
fn value(v: &str, how: Shown, from_1904: bool) -> String {
    let x = v.parse::<f64>().ok();
    match (how, x) {
        (Shown::Plain, _) | (_, None) => number(v),
        (Shown::Zeros(n), _) if v.bytes().all(|b| b.is_ascii_digit()) => format!("{:0>n$}", v),
        (Shown::Zeros(_), _) => number(v),
        (Shown::Percent, Some(x)) => format!("{}%", number(&(x * 100.0).to_string())),
        (_, Some(x)) => day(x, how, from_1904).unwrap_or_else(|| number(v)),
    }
}
fn excel(z: &Zip) -> Result<Paper, String> {
    let to = links(z, "xl/workbook.xml");
    let (mut l, mut from_1904): (Vec<(String, String, bool)>, bool) = (vec![], false);
    // (a program that wrote formulas and worked out none of them: it says so, and has put 0 for each)
    let mut later = false;
    for s in steps(&z.text("xl/workbook.xml")) {
        if let Step::Open(g) = s {
            match g.name {
                "calcPr" => later = g.get("fullCalcOnLoad").is_some_and(|v| v == "1" || v == "true"),
                "workbookPr" => from_1904 = g.get("date1904").is_some_and(|v| v == "1" || v == "true"),
                "sheet" => {
                    if let Some(f) = g.get("r:id").and_then(|i| to.get(&i)).filter(|f| z.has(f) && !f.contains("chartsheets")) {
                        l.push((line(&g.get("name").unwrap_or_default()), f.clone(), g.get("state").is_some_and(|s| s.contains("idden"))));
                    }
                }
                _ => {}
            }
        }
    }
    if l.is_empty() {
        l = numbered(z, "xl/worksheets/sheet").into_iter().enumerate().map(|(i, f)| (format!("{}", i + 1), f, false)).collect();
    }
    // the words of all cells stand in one list
    let mut shared: Vec<String> = vec![];
    let (mut on, mut sound, mut cur, mut small) = (false, false, String::new(), Small::default());
    for s in steps(&z.text("xl/sharedStrings.xml")) {
        match s {
            Step::Open(g) => match g.name {
                "si" => {
                    cur.clear();
                    small = Small::default();
                    if g.empty { shared.push(String::new()) }
                }
                "t" => on = !g.empty,
                // (how a Japanese word is spoken)
                "rPh" => sound = !g.empty,
                "r" => small.level = 0,
                "vertAlign" => small.level = level(g.get("val")),
                _ => {}
            },
            Step::Close("t") => on = false,
            Step::Close("rPh") => sound = false,
            Step::Close("si") => shared.push(cell(&cur)),
            Step::Text(t) if on && !sound => {
                let t = plain(t);
                cur.push_str(small.sign(&cur, &t));
                cur.push_str(&t);
            }
            Step::Raw(t) if on && !sound => cur.push_str(t),
            _ => {}
        }
    }
    let how = looks(&z.text("xl/styles.xml"));
    let (mut pages, mut notes, mut size) = (vec![], vec![], 0);
    for (name, f, hidden) in l.into_iter().take(1_000) {
        let (o, rows, columns) = sheet(&z.text(&f), &shared, &how, (from_1904, later), MOST.saturating_sub(size));
        size += o.t.len();
        if hidden {
            notes.push(format!("The sheet {} is hidden in Excel.", name));
        }
        unseen(&name, &rows, &columns, &mut notes);
        if o.full {
            notes.push(format!("The sheet {} is very large; only its first {} rows were read.", name, o.line));
        }
        pages.push((format!("sheet {}", name), o.t));
    }
    // what lies over the cells
    let mut l: Vec<&str> = z.names().filter(|n| n.starts_with("xl/drawings/drawing")).collect();
    l.sort_by_key(|n| (n.len(), *n));
    let t: String = l.into_iter().take(50).map(|n| format!("{}\n{}", words(&z.text(n)), diagrams(z, n))).filter(|t| !t.trim().is_empty()).collect::<Vec<_>>().join(" / ").split_whitespace().take(100).collect::<Vec<_>>().join(" ");
    if !t.is_empty() {
        notes.push(format!("In boxes that lie over the cells stands: {}", t.chars().take(400).collect::<String>()));
    }
    if z.names().any(|n| n.starts_with("xl/comments") || n.starts_with("xl/threadedComments")) {
        notes.push("Some cells have comments, which are not read here.".into());
    }
    Ok(Paper { kind: "Excel file", unit: "sheet", pages, notes })
}
/// "C" for 3
fn column(mut n: usize) -> String {
    let mut s = String::new();
    while n > 0 {
        s.insert(0, (b'A' + ((n - 1) % 26) as u8) as char);
        n = (n - 1) / 26;
    }
    s
}
/// rows and columns that are read here and hidden in the sheet
fn unseen(name: &str, rows: &[usize], columns: &[usize], notes: &mut Vec<String>) {
    let l: Vec<String> = [(rows, "row", true), (columns, "column", false)].iter().filter(|x| !x.0.is_empty()).map(|(l, what, n)| format!("{} {}", what, ranges(l, |i| if *n { i.to_string() } else { column(i) }))).collect();
    if !l.is_empty() {
        notes.push(format!("In the sheet {}, hidden where it is normally read: {}.", name, l.join("; ")));
    }
}
/// for each style of a cell: how its number is shown
fn looks(x: &str) -> Vec<Shown> {
    let (mut own, mut out, mut on): (HashMap<u32, Shown>, Vec<Shown>, bool) = (HashMap::new(), vec![], false);
    for s in steps(x) {
        match s {
            Step::Open(g) if g.name == "numFmt" => {
                if let Some(id) = g.get("numFmtId").and_then(|i| i.parse().ok()) {
                    own.insert(id, shown(&g.get("formatCode").unwrap_or_default()));
                }
            }
            Step::Open(g) if g.name == "cellXfs" => on = !g.empty,
            Step::Close("cellXfs") => on = false,
            Step::Open(g) if on && g.name == "xf" => {
                let id = g.get("numFmtId").and_then(|i| i.parse().ok()).unwrap_or(0);
                out.push(own.get(&id).copied().unwrap_or(match id {
                    9 | 10 => Shown::Percent,
                    14..=17 | 27..=31 | 36 | 50..=58 => Shown::Day,
                    18..=21 | 45 => Shown::Time(false),
                    46 => Shown::Span(false),
                    47 => Shown::Time(true),
                    22 => Shown::Both,
                    _ => Shown::Plain,
                }));
            }
            _ => {}
        }
    }
    out
}
/// a cell's text on one line, as long as one can be in Excel
fn cell(t: &str) -> String {
    let mut t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.len() > CELL {
        t.truncate(t.floor_char_boundary(CELL));
        t.push_str("...");
    }
    t
}
const CELL: usize = 32_767;
/// a name from a file, safe on one line
pub fn line(t: &str) -> String {
    t.chars().map(|c| if c.is_control() || c == '\u{2028}' || c == '\u{2029}' { ' ' } else { c }).take(120).collect::<String>().trim().to_string()
}
/// a sheet while it is written: a line for each row, at its own number, with tabs between its cells. What is empty is written only
/// when something comes after it, and everything is counted before it is written: a file that names the last cell of a million
/// rows, or one long text in every cell, costs nothing
struct Grid {
    t: String,
    most: usize,
    full: bool,
    /// the line that is being written, and the row and the column (from 1) its last words stand in
    line: usize,
    row: usize,
    col: usize,
    /// where that line begins
    at: usize,
}
impl Grid {
    fn new(most: usize) -> Grid {
        Grid { t: String::new(), most, full: false, line: 1, row: 1, col: 0, at: 0 }
    }
    fn begin(&mut self, row: usize) {
        self.row = row.clamp(1, ROWS);
    }
    fn put(&mut self, col: usize, s: &str) {
        if s.is_empty() || self.full {
            return;
        }
        let down = self.row.saturating_sub(self.line);
        let from = if down > 0 { 0 } else { self.col };
        let col = col.max(from + 1);
        let tabs = col - from.max(1);
        if self.t.len() + down + tabs + s.len() > self.most {
            self.full = true;
            return;
        }
        if down > 0 {
            self.t.push_str(&"\n".repeat(down));
            (self.line, self.at) = (self.row, self.t.len());
        }
        self.t.push_str(&"\t".repeat(tabs));
        self.t.push_str(s);
        self.col = col;
    }
    /// the row that was just written, `n` times more
    fn again(&mut self, n: usize) {
        if self.line != self.row {
            return;
        }
        let l = format!("\n{}", &self.t[self.at..]);
        for _ in 0..n.min(ROWS - self.line.min(ROWS)) {
            if self.t.len() + l.len() > self.most {
                self.full = true;
                return;
            }
            self.at = self.t.len() + 1;
            self.t.push_str(&l);
            self.line += 1;
        }
        self.row = self.line;
    }
}
/// one sheet, and which of its rows and columns with something in them are hidden
fn sheet(x: &str, shared: &[String], how: &[Shown], (from_1904, later): (bool, bool), most: usize) -> (Grid, Vec<usize>, Vec<usize>) {
    let mut o = Grid::new(most);
    // the row and the column (from 1) of the cell that is being read
    let (mut row, mut col, mut widest) = (0usize, 0usize, 0usize);
    let (mut kind, mut style, mut v, mut f, mut on, mut sound, mut small) = (String::new(), 0usize, String::new(), String::new(), "", false, Small::default());
    let (mut away, mut hidden, mut columns): (bool, Vec<usize>, Vec<(usize, usize)>) = (false, vec![], vec![]);
    for s in steps(x) {
        if o.full {
            break;
        }
        match s {
            Step::Open(g) => match g.name {
                "col" if is_true(&g, "hidden") => {
                    let n = |k: &str| g.get(k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                    if columns.len() < 1_000 { columns.push((n("min").max(1), n("max").min(16_384))) }
                }
                "row" => {
                    // (an empty row is left out of the file: its place is kept, so that a row has its own number)
                    o.full |= row >= ROWS;
                    row = g.get("r").and_then(|r| r.parse::<usize>().ok()).unwrap_or(row + 1).max(row + 1).min(ROWS);
                    (col, away) = (0, is_true(&g, "hidden"));
                    o.begin(row);
                }
                "c" => {
                    let at = g.get("r").map(|r| r.bytes().take_while(|b| b.is_ascii_alphabetic()).fold(0usize, |n, b| (n * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1).min(99_999))).unwrap_or(0);
                    col = if at == 0 { col + 1 } else { at };
                    (kind, style) = (g.get("t").unwrap_or_default(), g.get("s").and_then(|s| s.parse().ok()).unwrap_or(usize::MAX));
                    (v, f, small) = (String::new(), String::new(), Small::default());
                }
                "v" | "t" if !g.empty => on = "v",
                "f" if !g.empty => on = "f",
                "rPh" => sound = !g.empty,
                "r" => small.level = 0,
                "vertAlign" => small.level = level(g.get("val")),
                _ => {}
            },
            Step::Close("v" | "t" | "f") => on = "",
            Step::Close("rPh") => sound = false,
            Step::Close("c") if col <= 16_384 => {
                let own;
                let t = match kind.as_str() {
                    "s" => v.trim().parse::<usize>().ok().and_then(|i| shared.get(i)).map_or("", String::as_str),
                    k => {
                        own = match k {
                            "inlineStr" | "str" | "e" | "d" => cell(&v),
                            "b" => if v.trim() == "1" { "TRUE".into() } else { "FALSE".into() },
                            // (a file no Excel has opened yet has the formula and not what comes out of it)
                            _ if (v.trim().is_empty() || later && v.trim() == "0") && !f.is_empty() => format!("={}", cell(&f)),
                            _ => cell(&value(v.trim(), how.get(style).copied().unwrap_or(Shown::Plain), from_1904)),
                        };
                        own.as_str()
                    }
                };
                o.put(col, t);
                if !t.is_empty() {
                    widest = widest.max(col);
                    if away && hidden.last() != Some(&row) { hidden.push(row) }
                }
            }
            Step::Text(t) if on == "v" && !sound => {
                let t = plain(t);
                v.push_str(small.sign(&v, &t));
                v.push_str(&t);
            }
            Step::Text(t) if on == "f" => f.push_str(&plain(t)),
            Step::Raw(t) if on == "v" => v.push_str(t),
            _ => {}
        }
    }
    let mut c: Vec<usize> = columns.into_iter().flat_map(|(a, b)| a..=b.min(widest)).take(16_384).collect();
    c.sort_unstable();
    c.dedup();
    (o, hidden, c)
}
fn is_true(g: &Tag, k: &str) -> bool {
    g.get(k).is_some_and(|v| v == "1" || v == "true")
}

// ------------------------------------------------------------------------------------------------ OpenDocument, e-books

/// what the names of styles stand for: raised or lowered letters, hidden words, hidden slides and sheets
#[derive(Default)]
struct Looks {
    letters: HashMap<String, (i8, bool)>,
    hidden: HashSet<String>,
}
impl Looks {
    fn read(&mut self, x: &str) {
        let mut name = String::new();
        for s in steps(x) {
            let Step::Open(g) = s else { continue };
            let is = |k: &str, v: &str| g.get(k).as_deref() == Some(v);
            match g.name {
                "style" => name = g.get("style:name").unwrap_or_default(),
                "text-properties" => {
                    let p = g.get("style:text-position").unwrap_or_default();
                    let up = if p.starts_with("super") { 1 } else if p.starts_with("sub") || p.starts_with('-') { -1 } else { p.split('%').next().and_then(|n| n.parse::<f64>().ok()).map_or(0, |n| (n > 0.0) as i8) };
                    let hide = is("text:display", "none");
                    if up != 0 || hide {
                        self.letters.insert(name.clone(), (up, hide));
                    }
                }
                "drawing-page-properties" if is("presentation:visibility", "hidden") => { self.hidden.insert(name.clone()); }
                "table-properties" if is("table:display", "false") => { self.hidden.insert(name.clone()); }
                "body" => break,
                _ => {}
            }
        }
    }
}
/// headers and footers: true for one at the top of the page
fn odf_edges(x: &str) -> Vec<(bool, String)> {
    let (mut l, mut open): (Vec<(bool, String)>, Option<(&str, String)>) = (vec![], None);
    let mut no = 0usize;
    for s in steps(x) {
        match s {
            Step::Open(g) if open.is_none() && !g.empty && (g.name.starts_with("header") || g.name.starts_with("footer")) && !g.name.ends_with("style") => open = Some((g.name, String::new())),
            Step::Open(g) if !g.empty && ["page-number", "page-count"].contains(&g.name) => no += 1,
            Step::Close("page-number" | "page-count") => no = no.saturating_sub(1),
            Step::Close(n) if open.as_ref().is_some_and(|o| o.0 == n) => if let Some((n, t)) = open.take() { l.push((n.starts_with('h'), t)) },
            Step::Close("p") => if let Some(o) = open.as_mut() { o.1.push(' ') },
            Step::Text(t) if no == 0 => if let Some(o) = open.as_mut() { o.1.push_str(&plain(t)) },
            _ => {}
        }
        if l.len() > 100 {
            break;
        }
    }
    l
}
/// a remark somebody pinned to the text or to a cell
#[derive(Default)]
struct Remark {
    who: String,
    what: String,
    on: u8,
}
/// the same as counted(), in the open formats: does a list set numbers itself?
fn odf_counted(style: &str, x: &str) -> bool {
    let (mut kinds, mut name, mut open): (HashMap<String, [bool; 10]>, _, Vec<Option<String>>) = (HashMap::new(), String::new(), vec![]);
    for s in steps(style).chain(steps(x)) {
        match s {
            Step::Open(g) => match g.name {
                "list-style" => name = g.get("style:name").unwrap_or_default(),
                "list-level-style-number" if g.get("style:num-format").is_some_and(|f| !f.is_empty()) => {
                    let n = g.get("text:level").and_then(|l| l.parse::<usize>().ok()).unwrap_or(1).clamp(1, 10);
                    kinds.entry(name.clone()).or_default()[n - 1] = true;
                }
                // (a list in a list goes on with the style of the outer one)
                "list" if !g.empty => open.push(g.get("text:style-name").or(open.last().cloned().flatten())),
                "list-item" if open.last().and_then(Option::as_ref).and_then(|n| kinds.get(n)).is_some_and(|k| k[(open.len() - 1).min(9)]) => return true,
                _ => {}
            },
            Step::Close("list") => { open.pop(); }
            _ => {}
        }
    }
    false
}
fn open_document(z: &Zip, of: &str) -> Result<Paper, String> {
    if z.text("META-INF/manifest.xml").contains("encryption-data") {
        return Err("it is locked with a password".into());
    }
    let x = z.text("content.xml");
    let (kind, unit) = if of.contains("spreadsheet") { ("OpenDocument sheets", "sheet") } else if of.contains("presentation") { ("OpenDocument slides", "slide") } else { ("OpenDocument text", "") };
    let (sheets, slides) = (unit == "sheet", unit == "slide");
    let style = z.text("styles.xml");
    let mut looks = Looks::default();
    looks.read(&style);
    looks.read(&x);
    let (mut pages, mut notes): (Pages, Vec<String>) = (vec![], vec![]);
    let (mut o, mut size, mut full, mut secret) = (Out::default(), 0usize, false, false);
    // paragraphs that are open; cells, one in the other; the words of the outermost one
    let (mut depth, mut cells, mut cur) = (0usize, 0usize, Out::default());
    // what is left out with all that is in it; what lies over the cells of a sheet; a remark
    let (mut skip, mut over, mut remark): (Option<(&str, usize)>, usize, Option<Remark>) = (None, 0, None);
    let (mut aside, mut pinned) = (String::new(), String::new());
    let mut spans: Vec<(i8, bool)> = vec![];
    // the table: rows and cells that repeat are written once, with their number
    let mut grid = Grid::new(MOST);
    let (mut name, mut hidden_page) = (String::new(), false);
    let (mut row, mut rows, mut col, mut times, mut away) = (1usize, 1usize, 0usize, 1usize, false);
    let (mut columns, mut hidden_rows, mut hidden_columns, mut widest) = (0usize, vec![], vec![], 0usize);
    let mut hidden_pages = vec![];
    let many = |g: &Tag, k: &str| g.get(k).and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).max(1);
    let gone = |g: &Tag| g.get("table:visibility").is_some_and(|v| v != "visible");
    for s in steps(&x) {
        if full || o.full || grid.full || size > MOST {
            full = true;
            break;
        }
        if let Some((n, deep)) = skip {
            let deep = match &s {
                Step::Open(g) if g.name == n && !g.empty => deep + 1,
                Step::Close(c) if *c == n => deep - 1,
                _ => deep,
            };
            skip = (deep > 0).then_some((n, deep));
            continue;
        }
        if let Some(r) = remark.as_mut() {
            match s {
                Step::Open(g) if !g.empty => r.on = match g.name { "creator" => 1, "date" | "date-string" | "creator-initials" => 0, "p" => 2, _ => r.on },
                Step::Close("p") => { r.what.push(' '); r.on = 0 }
                Step::Close("creator") => r.on = 0,
                Step::Close("annotation") => {
                    let t = format!(" [comment by {}: {}]", if r.who.is_empty() { "somebody" } else { &r.who }, r.what.trim());
                    // (in a cell it stands in front of what the cell holds)
                    if cells > 0 { pinned.push_str(&t) } else { o.add(&t) }
                    remark = None;
                }
                Step::Text(t) if r.on == 1 => r.who.push_str(&line(&plain(t))),
                Step::Text(t) if r.on == 2 => r.what.push_str(&plain(t)),
                _ => {}
            }
            continue;
        }
        let to = if cells > 0 { &mut cur } else { &mut o };
        match s {
            // (what was deleted while changes were kept; the number of a slide)
            Step::Open(g) if !g.empty && (g.name == "tracked-changes" || slides && g.name == "page-number") => skip = Some((g.name, 1)),
            Step::Open(g) if g.name == "annotation" && !g.empty => remark = Some(Remark::default()),
            Step::Open(g) if sheets && !g.empty && (over > 0 || ["shapes", "frame", "custom-shape"].contains(&g.name)) => over += 1,
            Step::Close(_) if over > 0 => {
                over -= 1;
                aside.push(' ');
            }
            Step::Text(t) if over > 0 => if aside.len() < 5_000 { aside.push_str(&plain(t)) },
            Step::Open(g) => match g.name {
                "table" if sheets => {
                    name = line(&g.get("table:name").unwrap_or_default());
                    hidden_page = g.get("table:style-name").is_some_and(|n| looks.hidden.contains(&n));
                    grid = Grid::new(MOST - size.min(MOST));
                    (row, rows, columns, widest) = (1, 0, 0, 0);
                    (hidden_rows, hidden_columns) = (vec![], vec![]);
                }
                "table" if cells == 0 => {
                    grid = Grid::new(MOST - o.t.len().min(MOST));
                    (row, rows) = (1, 0);
                }
                "table-column" if sheets => {
                    let n = many(&g, "table:number-columns-repeated").min(16_384 - columns.min(16_384));
                    if gone(&g) { hidden_columns.push((columns + 1, columns + n)) }
                    columns += n;
                }
                "page" if slides => {
                    o = Out::default();
                    if g.get("draw:style-name").is_some_and(|n| looks.hidden.contains(&n)) { hidden_pages.push(pages.len() + 1) }
                }
                "notes" if slides && !to.t.is_empty() => to.add("\nSpeaker's notes: "),
                "table-row" if cells == 0 => {
                    (row, full) = ((row + rows).min(ROWS), full || row + rows > ROWS);
                    rows = many(&g, "table:number-rows-repeated").min(ROWS);
                    (col, away) = (0, gone(&g));
                    grid.begin(row);
                }
                "table-cell" | "covered-table-cell" => {
                    if cells == 0 {
                        times = many(&g, "table:number-columns-repeated").min(16_384);
                        cur = Out::default();
                        pinned.clear();
                    }
                    if !g.empty { cells += 1 } else if cells == 0 { col += times }
                }
                "p" | "h" => {
                    depth += !g.empty as usize;
                    if g.name == "h" && cells == 0 && !sheets { o.add("# ") }
                }
                "span" if !g.empty => {
                    spans.push(g.get("text:style-name").and_then(|n| looks.letters.get(&n).copied()).unwrap_or_default());
                    (to.small.level, to.hide) = spans.last().copied().unwrap_or_default();
                }
                "note" if !g.empty => {
                    to.small = Small::default();
                    to.add("[note ");
                }
                "tab" => to.add(if cells > 0 { " " } else { "\t" }),
                "line-break" => to.add(if cells > 0 { " " } else { "\n" }),
                "s" => to.add(&" ".repeat(many(&g, "text:c").min(100))),
                // (a formula is a file of its own in there)
                "object" if !sheets => if let Some(f) = g.get("xlink:href") {
                    let f = z.text(&format!("{}/content.xml", f.trim_start_matches("./").trim_end_matches('/')));
                    if f.len() < 1 << 20 && f.contains("math") { to.add(&html(&f.replace("math:", "")).replace('\n', " ")) }
                },
                _ => {}
            },
            Step::Close(n) => match n {
                "p" | "h" => {
                    depth = depth.saturating_sub(1);
                    to.shown();
                    secret |= to.hidden;
                    to.add(if cells > 0 || depth > 0 { " " } else { "\n" });
                }
                "span" => {
                    spans.pop();
                    (to.small.level, to.hide) = spans.last().copied().unwrap_or_default();
                }
                "note-citation" => to.add(": "),
                "note" => {
                    let n = to.t.trim_end().len();
                    to.t.truncate(n);
                    to.add("]");
                }
                "table-cell" | "covered-table-cell" if cells > 1 => {
                    cells -= 1;
                    cur.add(" ");
                }
                "table-cell" | "covered-table-cell" => {
                    cells = 0;
                    let t = cell(&format!("{}{}", cur.t, pinned));
                    full |= cur.full;
                    if !t.is_empty() {
                        for i in 1..=times.min(16_384 - col.min(16_384)) {
                            grid.put(col + i, &t);
                        }
                        widest = widest.max(col + times);
                        if away && hidden_rows.last() != Some(&row) { hidden_rows.push(row) }
                    }
                    col += times;
                }
                "table-row" if cells > 0 => cur.add("; "),
                "table-row" => {
                    if rows > 1 { grid.again(rows - 1) }
                }
                "table" if sheets => {
                    let g = std::mem::replace(&mut grid, Grid::new(0));
                    size += g.t.len();
                    if hidden_page { notes.push(format!("The sheet {} is hidden where it is normally read.", name)) }
                    let mut c: Vec<usize> = hidden_columns.iter().flat_map(|(a, b): &(usize, usize)| *a..=*b.min(&widest)).collect();
                    c.dedup();
                    unseen(&name, &hidden_rows, &c, &mut notes);
                    pages.push((format!("sheet {}", name), g.t));
                }
                "table" if cells == 0 => {
                    let g = std::mem::replace(&mut grid, Grid::new(0));
                    o.add(&g.t);
                    o.add("\n");
                }
                "page" if slides => {
                    let t = tidy(&std::mem::take(&mut o).t);
                    size += t.len();
                    pages.push((format!("slide {}", pages.len() + 1), t));
                }
                _ => {}
            },
            Step::Text(t) if depth > 0 => to.say(&plain(t)),
            _ => {}
        }
    }
    full |= o.full || grid.full || size > MOST;
    too_long(full, &mut notes);
    if secret {
        notes.push(HIDDEN.into());
    }
    if odf_counted(&style, &x) {
        notes.push(COUNTED.into());
    }
    let aside: Vec<&str> = aside.split_whitespace().take(100).collect();
    if !aside.is_empty() {
        notes.push(format!("In boxes that lie over the cells stands: {}", aside.join(" ").chars().take(400).collect::<String>()));
    }
    if !hidden_pages.is_empty() {
        notes.push(format!("Hidden, so not shown to an audience: slide {}.", ranges(&hidden_pages, |n| n.to_string())));
    }
    if unit.is_empty() {
        if full { o.add(&grid.t) }
        let more = edges(odf_edges(&style).into_iter(), &mut notes);
        pages.push((String::new(), tidy(&format!("{}\n\n{}", o.t, more))));
    } else if full {
        pages.push(if sheets { (format!("sheet {}", name), grid.t) } else { (format!("slide {}", pages.len() + 1), tidy(&o.t)) });
    }
    Ok(Paper { kind, unit, pages, notes })
}

fn book(z: &Zip) -> Result<Paper, String> {
    // (fonts may be locked in any book; its words only where a shop allows no other program)
    if steps(&z.text("META-INF/encryption.xml")).any(|s| matches!(s, Step::Open(g) if g.name == "CipherReference" && g.get("URI").is_some_and(|u| [".xhtml", ".html", ".htm", ".xml"].iter().any(|e| u.to_lowercase().ends_with(e))))) {
        return Err("it is locked by the shop it comes from".into());
    }
    let list = steps(&z.text("META-INF/container.xml")).find_map(|s| match s { Step::Open(g) if g.name == "rootfile" => g.get("full-path"), _ => None }).ok_or("this file is damaged: its table of contents is missing")?;
    let dir = list.rsplit_once('/').map(|x| x.0).unwrap_or("");
    let (mut to, mut order, mut title, mut on): (HashMap<String, String>, Vec<String>, String, bool) = (HashMap::new(), vec![], String::new(), false);
    for s in steps(&z.text(&list)) {
        match s {
            Step::Open(g) if g.name == "item" => {
                if let (Some(i), Some(h)) = (g.get("id"), g.get("href")) {
                    to.insert(i, place(dir, &unquote(h.split('#').next().unwrap_or(""))));
                }
            }
            Step::Open(g) if g.name == "itemref" => order.extend(g.get("idref")),
            Step::Open(g) if g.name == "title" => on = title.is_empty() && !g.empty,
            Step::Close("title") => on = false,
            Step::Text(t) if on => title.push_str(&plain(t)),
            _ => {}
        }
    }
    let (mut pages, mut size, mut notes): (Pages, usize, Vec<String>) = (vec![], 0, vec![]);
    for f in order.iter().filter_map(|i| to.get(i)).take(5_000) {
        let t = html(&z.text(f));
        if !t.is_empty() {
            size += t.len();
            pages.push((format!("chapter {}", pages.len() + 1), t));
        }
        if size > MOST {
            break;
        }
    }
    too_long(size > MOST, &mut notes);
    if !title.trim().is_empty() {
        notes.insert(0, format!("Its title is \"{}\".", line(&title)));
    }
    Ok(Paper { kind: "e-book", unit: "chapter", pages, notes })
}
/// %20 in an address
fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ------------------------------------------------------------------------------------------------ RTF and mail

/// letters of one of Windows' alphabets (1252 is the western one)
fn letters(b: &[u8], page: u32) -> String {
    // (what calls itself UTF-8 and is not: the western alphabet)
    if b.is_empty() || page == 65001 {
        return decode(b);
    }
    crate::os::letters(b, page).unwrap_or_else(|| decode(b))
}
/// what holds inside one pair of brackets of an RTF file
#[derive(Clone, Copy)]
struct Group {
    /// it is no text: fonts, pictures, what other programs keep for themselves
    out: bool,
    /// how many signs stand in for a letter written as a number
    uc: usize,
    /// the alphabet of its font
    page: u32,
    small: i8,
    hide: bool,
    /// deleted, while changes are kept
    gone: bool,
    fonts: bool,
    /// a note begins here
    note: bool,
    /// 0: the text, 1: the top of the page, 2: its bottom
    to: usize,
}
fn rtf(b: &[u8]) -> (String, Vec<String>) {
    const NOT: [&str; 18] = ["colortbl", "stylesheet", "info", "pict", "object", "themedata", "colorschememapping", "datastore", "listtable", "listoverridetable", "rsidtbl", "generator", "fldinst", "xmlnstbl", "latentstyles", "ftnsep", "ftnsepc", "ftncn"];
    let mut o = [Out::default(), Out::default(), Out::default()];
    let mut open: Vec<Group> = vec![Group { out: false, uc: 1, page: 1252, small: 0, hide: false, gone: false, fonts: false, note: false, to: 0 }];
    let (mut wait, mut skip, mut high, mut i): (Vec<u8>, usize, u32, usize) = (vec![], 0, 0, 0);
    // each font's alphabet; the one of the whole file; the font that is described; a cell of a table is being written
    let (mut fonts, mut base, mut font, mut first, mut cell): (HashMap<i64, u32>, u32, i64, i64, bool) = (HashMap::new(), 1252, 0, 0, false);
    fn say(o: &mut Out, g: &Group, t: &str) {
        if !g.out && !g.gone {
            (o.small.level, o.hide) = (g.small, g.hide);
            o.say(t);
        }
    }
    while i < b.len() && !o[0].full {
        let g = *open.last().unwrap_or(&Group { out: true, uc: 1, page: 1252, small: 0, hide: false, gone: false, fonts: false, note: false, to: 0 });
        let c = b[i];
        i += 1;
        let mut byte = None;
        // (the letters so far, before anything about them changes. A letter may have two bytes, each written as \'xx)
        if !(c == b'\\' && b.get(i) == Some(&b'\'')) && !wait.is_empty() && matches!(c, b'\\' | b'{' | b'}') {
            say(&mut o[g.to], &g, &letters(&std::mem::take(&mut wait), g.page));
        }
        if c == b'\\' {
            let Some(&n) = b.get(i) else { break };
            if n.is_ascii_alphabetic() {
                let k = b[i..].iter().take(40).take_while(|c| c.is_ascii_alphabetic()).count();
                let word = std::str::from_utf8(&b[i..i + k]).unwrap_or("");
                i += k;
                let k = b[i..].iter().take(12).enumerate().take_while(|(j, c)| c.is_ascii_digit() || *j == 0 && **c == b'-').count();
                let num: Option<i64> = std::str::from_utf8(&b[i..i + k]).ok().and_then(|n| n.parse().ok());
                i += k;
                if b.get(i) == Some(&b' ') {
                    i += 1;
                }
                let sign = match word {
                    "par" | "line" | "sect" | "page" if cell => " ",
                    "par" | "line" | "row" | "page" | "sect" => "\n",
                    "tab" if cell => " ",
                    "tab" | "cell" => "\t",
                    "nestcell" => " ",
                    "nestrow" => "; ",
                    "emdash" => "\u{2014}",
                    "endash" => "\u{2013}",
                    "lquote" => "\u{2018}",
                    "rquote" => "\u{2019}",
                    "ldblquote" => "\u{201c}",
                    "rdblquote" => "\u{201d}",
                    "bullet" => "\u{2022}",
                    _ => "",
                };
                if !g.out && !sign.is_empty() {
                    let o = &mut o[g.to];
                    if sign == "\n" { o.shown() }
                    o.add(sign);
                }
                let on = num != Some(0);
                let Some(l) = open.last_mut() else { break };
                match word {
                    "ansicpg" => {
                        base = num.unwrap_or(1252).clamp(0, 65_535) as u32;
                        l.page = base;
                    }
                    "deff" => first = num.unwrap_or(0),
                    "fonttbl" => (l.out, l.fonts) = (true, true),
                    "f" if g.fonts => font = num.unwrap_or(0),
                    "f" => l.page = fonts.get(&num.unwrap_or(0)).copied().unwrap_or(base),
                    "fcharset" if g.fonts => if let Some(p) = charset(num.unwrap_or(0)) { fonts.insert(font, p); },
                    "cpg" if g.fonts => { fonts.insert(font, num.unwrap_or(1252).clamp(0, 65_535) as u32); }
                    "plain" => (l.small, l.hide, l.gone, l.page) = (0, false, false, fonts.get(&first).copied().unwrap_or(base)),
                    "super" => l.small = on as i8,
                    "sub" => l.small = -(on as i8),
                    "up" => l.small = num.unwrap_or(6).signum() as i8,
                    "dn" => l.small = -num.unwrap_or(6).signum() as i8,
                    "nosupersub" => l.small = 0,
                    "v" => l.hide = on,
                    "deleted" => l.gone = on,
                    "intbl" => cell = true,
                    "pard" | "row" => cell = false,
                    "footnote" if !g.out => {
                        l.note = true;
                        o[g.to].small = Small::default();
                        o[g.to].add("[note: ");
                    }
                    "header" | "headerl" | "headerr" | "headerf" => l.to = 1,
                    "footer" | "footerl" | "footerr" | "footerf" => l.to = 2,
                    "uc" => l.uc = num.unwrap_or(1).clamp(0, 10) as usize,
                    "bin" => i = i.saturating_add(num.unwrap_or(0).max(0) as usize),
                    "u" => {
                        let u = num.unwrap_or(0).rem_euclid(65_536) as u32;
                        skip = g.uc;
                        // (a sign beyond the first 65,536 comes in two halves)
                        let c = match u {
                            0xd800..=0xdbff => { high = u; None }
                            0xdc00..=0xdfff if high != 0 => char::from_u32(0x10000 + ((high - 0xd800) << 10) + (u - 0xdc00)),
                            _ => Some(char::from_u32(u).filter(|c| !c.is_control()).unwrap_or(' ')),
                        };
                        if let Some(c) = c { say(&mut o[g.to], &g, &c.to_string()) }
                    }
                    w if NOT.contains(&w) => l.out = true,
                    _ => {}
                }
                continue;
            }
            i += 1;
            match n {
                b'\'' => {
                    byte = b.get(i..i + 2).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
                    i += 2;
                }
                // (what follows is for programs that know it; a footnote is known here)
                b'*' => if !b[i..].trim_ascii_start().starts_with(b"\\footnote") && let Some(l) = open.last_mut() { l.out = true },
                b'~' => byte = Some(b' '),
                b'_' => byte = Some(b'-'),
                b'\\' | b'{' | b'}' => byte = Some(n),
                b'\n' | b'\r' if !g.out => o[g.to].add("\n"),
                _ => {}
            }
        } else if c == b'{' {
            // (brackets in brackets without end: no such text is one)
            if open.len() > 5_000 {
                break;
            }
            open.push(Group { note: false, ..g });
            skip = 0;
        } else if c == b'}' {
            if g.note {
                let o = &mut o[g.to];
                o.shown();
                o.t.truncate(o.t.trim_end().len());
                o.add("]");
            }
            if open.len() > 1 {
                open.pop();
            }
            skip = 0;
        } else if c != b'\r' && c != b'\n' {
            byte = Some(c);
        }
        if let Some(c) = byte {
            if skip > 0 {
                skip -= 1;
            } else if !g.out && !g.gone {
                wait.push(c);
            }
        }
    }
    if let Some(g) = open.last() { say(&mut o[g.to], g, &letters(&wait, g.page)) }
    let mut notes = vec![];
    too_long(o[0].full, &mut notes);
    if o.iter().any(|o| o.hidden) {
        notes.push(HIDDEN.into());
    }
    let [text, top, bottom] = o;
    let more = edges([(true, top.t), (false, bottom.t)].into_iter(), &mut notes);
    // (a row of a table ends with the end of its last cell)
    (tidy(&format!("{}\n\n{}", text.t, more)), notes)
}
/// the alphabet of a font, by the number RTF and Windows give it. (0 and 1: that of the whole file)
fn charset(n: i64) -> Option<u32> {
    Some(match n {
        77 => 10000,
        128 => 932,
        129 => 949,
        130 => 1361,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        255 => 850,
        _ => return None,
    })
}

/// the alphabet a mail names
fn alphabet(name: &str) -> u32 {
    let n = name.trim_matches(['"', '\'', ' ']).to_lowercase();
    let last = |p: &str| n.strip_prefix(p).and_then(|r| r.parse::<u32>().ok());
    match n.as_str() {
        "" | "utf-8" | "utf8" | "us-ascii" | "ascii" => 65001,
        "utf-7" | "unicode-1-1-utf-7" => 65000,
        "iso-8859-1" | "latin1" | "iso_8859-1" => 1252,
        // (the letters of Hebrew and Arabic in the order they are read in)
        "iso-8859-8-i" | "iso-8859-8-e" => 28598,
        "iso-8859-6-i" | "iso-8859-6-e" => 28596,
        "iso-8859-11" | "tis-620" => 874,
        "macintosh" | "mac" | "x-mac-roman" => 10000,
        "shift_jis" | "shift-jis" | "sjis" | "x-sjis" | "cp932" | "windows-31j" => 932,
        "gb2312" | "gbk" | "euc-cn" => 936,
        "gb18030" => 54936,
        "euc-kr" | "ks_c_5601-1987" => 949,
        "big5" | "big5-hkscs" => 950,
        "iso-2022-jp" => 50220,
        "euc-jp" => 20932,
        "koi8-r" => 20866,
        "koi8-u" => 21866,
        _ => last("windows-").or(last("cp")).or(last("iso-8859-").map(|k| 28_590 + k)).unwrap_or(65001),
    }
}
fn base64(s: &[u8]) -> Vec<u8> {
    let (mut out, mut acc, mut n) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for c in s {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        acc = acc << 6 | v as u32;
        n += 1;
        if n == 4 {
            out.extend(&acc.to_be_bytes()[1..]);
            (acc, n) = (0, 0);
        }
    }
    match n {
        2 => out.push((acc >> 4) as u8),
        3 => out.extend(&((acc >> 2) as u16).to_be_bytes()),
        _ => {}
    }
    out
}
/// =E9 in a mail; in a heading _ is a blank
fn quoted(s: &[u8], heading: bool) -> Vec<u8> {
    let (mut out, mut i) = (Vec::with_capacity(s.len()), 0);
    while i < s.len() {
        let c = s[i];
        i += 1;
        if c == b'=' {
            if s[i..].starts_with(b"\r\n") {
                i += 2;
                continue;
            }
            if s.get(i) == Some(&b'\n') {
                i += 1;
                continue;
            }
            if let Some(v) = s.get(i..i + 2).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
                out.push(v);
                i += 2;
                continue;
            }
        }
        out.push(if heading && c == b'_' { b' ' } else { c });
    }
    out
}
/// "=?utf-8?B?...?=" in a heading of a mail, as one reads it
fn heading(v: &str) -> String {
    let (mut out, mut r) = (String::new(), v);
    // (a letter of several bytes may be cut in two between one piece and the next: the bytes of an alphabet are put together first)
    let mut had: Option<(u32, Vec<u8>)> = None;
    let flush = |out: &mut String, had: &mut Option<(u32, Vec<u8>)>| if let Some((page, b)) = had.take() { out.push_str(&letters(&b, page)) };
    while let Some(i) = r.find("=?") {
        let p: Vec<&str> = r[i + 2..].splitn(4, '?').collect();
        let [set, how, text, rest] = p[..] else { break };
        let Some(rest) = rest.strip_prefix('=') else {
            flush(&mut out, &mut had);
            out.push_str(&r[..i + 2]);
            r = &r[i + 2..];
            continue;
        };
        // (blanks between two such pieces do not count)
        if !(r[..i].trim().is_empty() && had.is_some()) {
            flush(&mut out, &mut had);
            out.push_str(&r[..i]);
        }
        let b = if how.eq_ignore_ascii_case("b") { base64(text.as_bytes()) } else { quoted(text.as_bytes(), true) };
        let page = alphabet(set.split('*').next().unwrap_or(""));
        if had.as_ref().is_some_and(|h| h.0 != page) {
            flush(&mut out, &mut had);
        }
        had.get_or_insert_with(|| (page, vec![])).1.extend(b);
        r = rest;
    }
    flush(&mut out, &mut had);
    out.push_str(r);
    out.chars().map(|c| if c.is_control() { ' ' } else { c }).take(2_000).collect::<String>().trim().to_string()
}
/// what stands behind name= in a heading such as Content-Type. A long one comes in numbered pieces (name*0=, name*1*=), and a ; within quotes
/// ends nothing
fn field(v: &str, name: &str) -> Option<String> {
    let mut on = false;
    let mut pieces: Vec<(usize, String)> = vec![];
    for p in v.split(|c: char| { on ^= c == '"'; c == ';' && !on }).skip(1) {
        let Some((k, x)) = p.split_once('=') else { continue };
        let k = k.trim().to_lowercase();
        let Some(k) = k.strip_prefix(name).filter(|r| r.is_empty() || r.starts_with('*')) else { continue };
        let x = x.trim().trim_matches('"');
        let coded = k.ends_with('*');
        // (utf-8''na%C3%AFve.pdf; only the first piece says the alphabet)
        let x = if coded { x.split_once("''").map_or(x, |x| x.1).to_string() } else { x.replace('%', "%25") };
        match k.trim_matches('*').parse() {
            Ok(n) => pieces.push((n, x)),
            Err(_) => return Some(unquote(&x)),
        }
    }
    pieces.sort_by_key(|p| p.0);
    (!pieces.is_empty()).then(|| unquote(&pieces.iter().map(|p| p.1.as_str()).collect::<String>()))
}
struct Mail {
    text: String,
    /// kept for when there is no plain text
    html: String,
    with: Vec<String>,
}
fn split_mail(b: &[u8]) -> (Vec<(String, String)>, &[u8]) {
    let (mut heads, mut i): (Vec<(String, String)>, usize) = (vec![], 0);
    while i < b.len() && heads.len() < 1_000 {
        let n = b[i..].iter().position(|c| *c == b'\n').map(|n| i + n + 1).unwrap_or(b.len());
        let l = decode(&b[i..n]);
        i = n;
        let l = l.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            break;
        }
        if l.starts_with([' ', '\t']) {
            if let Some(h) = heads.last_mut().filter(|h| h.1.len() < 20_000) {
                h.1.push_str(l);
            }
        } else if let Some((k, v)) = l.split_once(':') {
            heads.push((k.trim().to_lowercase(), v.trim().to_string()));
        }
    }
    (heads, &b[i..])
}
fn part_of_mail(b: &[u8], depth: usize, m: &mut Mail) {
    let (heads, body) = split_mail(b);
    let get = |k: &str| heads.iter().find(|h| h.0 == k).map(|h| h.1.as_str()).unwrap_or("");
    let kind = get("content-type");
    let low = kind.to_lowercase();
    if low.starts_with("multipart/") && depth < 10 {
        let Some(mark) = field(kind, "boundary").filter(|k| !k.is_empty()).map(|k| format!("--{}", k).into_bytes()) else { return };
        let (mut from, mut i) = (None, 0);
        while i < body.len() && m.with.len() < 500 {
            let n = body[i..].iter().position(|c| *c == b'\n').map(|n| i + n + 1).unwrap_or(body.len());
            // (the line is the mark and nothing else: another one may begin like it)
            if body[i..n].strip_prefix(&mark[..]).is_some_and(|r| matches!(r.trim_ascii(), b"" | b"--")) {
                if let Some(f) = from {
                    part_of_mail(&body[f..i], depth + 1, m);
                }
                from = Some(n);
                if body[i + mark.len()..n].trim_ascii() == b"--" {
                    return;
                }
            }
            i = n;
        }
        // (broken off: what there is of the last part)
        if let Some(f) = from {
            part_of_mail(&body[f..], depth + 1, m);
        }
        return;
    }
    let bytes = match get("content-transfer-encoding").to_lowercase().as_str() {
        "base64" => base64(body),
        "quoted-printable" => quoted(body, false),
        _ => body.to_vec(),
    };
    let name = field(get("content-disposition"), "filename").or_else(|| field(kind, "name")).map(|n| line(&heading(&n)));
    if name.is_some() || get("content-disposition").to_lowercase().starts_with("attachment") || !low.is_empty() && !low.starts_with("text/") {
        m.with.push(format!("{} ({})", name.unwrap_or_else(|| line(low.split(';').next().unwrap_or("a file"))), crate::attach::size(bytes.len() as u64)));
        return;
    }
    let t = letters(&bytes, alphabet(&field(kind, "charset").unwrap_or_default()));
    if low.starts_with("text/html") {
        m.html.push_str(&html(&t));
    } else {
        m.text.push_str(t.trim_end());
        m.text.push('\n');
    }
}
fn mail(b: &[u8]) -> String {
    let (heads, _) = split_mail(b);
    let mut m = Mail { text: String::new(), html: String::new(), with: vec![] };
    part_of_mail(b, 0, &mut m);
    let mut o = String::new();
    for k in ["From", "To", "Cc", "Date", "Subject"] {
        if let Some(h) = heads.iter().find(|h| h.0 == k.to_lowercase()) {
            o.push_str(&format!("{}: {}\n", k, heading(&h.1)));
        }
    }
    if !m.with.is_empty() {
        o.push_str(&format!("Files that came with it (they cannot be opened from here): {}\n", m.with.join(", ")));
    }
    // (many mails have their words only on the page, and in plain text a line that says so)
    let stub = m.text.trim().len() < 300 && m.html.len() > 3 * m.text.trim().len();
    o.push_str(&format!("\n{}", if stub { &m.html } else { &m.text }));
    tidy(&o)
}

#[cfg(test)]
mod tests {
    use super::super::zip::{bomb, made};
    use super::*;
    fn of(name: &str, parts: &[(&str, &str)], raw: Option<(&str, &[u8])>) -> Paper {
        let d = crate::toolbox::test_dir("papers");
        let f = d.join(name);
        made(&f, parts, raw);
        let r = read(&f, b"PK\x03\x04").unwrap().unwrap();
        std::fs::remove_dir_all(d).unwrap();
        r
    }
    const RELS: &str = "xl/_rels/workbook.xml.rels";

    #[test]
    fn word_page_by_page() {
        let p = |t: &str| format!("<w:p><w:r>{}</w:r></w:p>", t);
        let body = format!("<w:document><w:body><w:p><w:pPr><w:pStyle w:val=\"Heading1\"/><w:tabs><w:tab w:val=\"left\"/></w:tabs></w:pPr><w:r><w:t>Lease &amp; rules</w:t></w:r></w:p>{}{}{}<w:tbl><w:tr><w:tc>{}{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl></w:body></w:document>",
            p("<w:t>One</w:t><w:tab/><w:t xml:space=\"preserve\"> two</w:t><w:footnoteReference w:id=\"2\"/>"), p("<w:br w:type=\"page\"/>"), p("<w:lastRenderedPageBreak/><w:t>Second</w:t><w:delText>gone</w:delText>"), p("<w:t>a</w:t>"), p("<w:t>b</w:t>"), p("<w:t>c</w:t>"));
        let notes = "<w:footnotes><w:footnote w:id=\"2\"><w:p><w:r><w:t>See law</w:t></w:r></w:p></w:footnote></w:footnotes>";
        let r = of("a.docx", &[("word/document.xml", &body), ("word/footnotes.xml", notes), ("word/comments.xml", "<w:comments><w:comment w:id=\"0\" w:author=\"Ann\nB\"><w:p><w:r><w:t>Really?</w:t></w:r></w:p></w:comment></w:comments>")], None);
        assert_eq!(r.pages, [("page 1".into(), "# Lease & rules\nOne\t two[note 1]".into()), ("page 2".into(), "Second\na b\tc".into()), ("notes".into(), "Note 1: See law\nComment 0 by Ann B: Really?".to_string())]);
        // a German Word gives its styles numbers of its own
        let look = "<w:styles><w:style w:styleId=\"berschrift1\"><w:name w:val=\"heading 1\"/></w:style><w:style w:styleId=\"Kapitel\"><w:name w:val=\"Kapitel\"/><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr></w:style><w:style w:styleId=\"Standard\"><w:name w:val=\"Normal\"/></w:style></w:styles>";
        let s = |id: &str| format!("<w:p><w:pPr><w:pStyle w:val=\"{}\"/></w:pPr><w:r><w:t>{}</w:t></w:r></w:p>", id, id);
        let r = of("g.docx", &[("word/document.xml", &format!("<w:document>{}{}{}</w:document>", s("berschrift1"), s("Kapitel"), s("Standard"))), ("word/styles.xml", look)], None);
        assert_eq!(r.pages[0].1, "# berschrift1\n# Kapitel\nStandard");
        // no page marks in it: one text
        let r = of("b.docx", &[("word/document.xml", &format!("<w:document>{}{}</w:document>", p("<w:t>x</w:t>"), p("<w:t>y</w:t>")))], None);
        assert_eq!((r.unit, r.pages), ("", vec![(String::new(), "x\ny".to_string())]));
    }
    #[test]
    fn excel_as_one_sees_it() {
        let c = |r: &str, more: &str, v: &str| format!("<c r=\"{}\"{}><v>{}</v></c>", r, more, v);
        let rows = format!("<row r=\"1\">{}{}</row><row r=\"4\">{}{}{}{}{}<c r=\"H4\"><f>SUM(A1:A3)</f></c></row>", c("A1", " t=\"s\"", "0"), c("C1", " t=\"s\"", "1"), c("A4", " s=\"1\"", "46082"), c("B4", "", "0.30000000000000004"), c("C4", " s=\"2\"", "0.19"), c("D4", " s=\"3\"", "46082.5"), c("E4", " t=\"b\"", "1"));
        let wb = "<workbook><sheets><sheet name=\"Old\" sheetId=\"1\" state=\"hidden\" r:id=\"r1\"/><sheet name=\"Prices &amp; more\" sheetId=\"2\" r:id=\"r2\"/></sheets></workbook>";
        let r = of("a.xlsx", &[("xl/workbook.xml", wb), (RELS, "<R><Relationship Id=\"r1\" Target=\"/xl/worksheets/sheet1.xml\"/><Relationship Id=\"r2\" Target=\"worksheets/sheet2.xml\"/></R>"),
            ("xl/styles.xml", "<s><numFmts><numFmt numFmtId=\"164\" formatCode=\"yyyy\\-mm\\-dd\\ hh:mm\"/></numFmts><cellStyleXfs><xf numFmtId=\"9\"/></cellStyleXfs><cellXfs><xf numFmtId=\"0\"/><xf numFmtId=\"14\"/><xf numFmtId=\"9\"/><xf numFmtId=\"164\"/></cellXfs></s>"),
            ("xl/sharedStrings.xml", "<sst><si><t>Item</t></si><si><r><t>Two\nlines</t></r><rPh><t>x</t></rPh></si></sst>"), ("xl/worksheets/sheet1.xml", "<w/>"), ("xl/worksheets/sheet2.xml", &format!("<worksheet><sheetData>{}</sheetData></worksheet>", rows))], None);
        assert_eq!(r.pages[1], ("sheet Prices & more".into(), "Item\t\tTwo lines\n\n\n2026-03-01\t0.3\t19%\t2026-03-01 12:00\tTRUE\t\t\t=SUM(A1:A3)".into()));
        assert!(r.pages[0].0 == "sheet Old" && r.notes[0].contains("Old is hidden"), "{:?}", r.notes);
        assert_eq!([shown("General"), shown("#,##0.00 \"days\""), shown("[$-409]h:mm AM/PM"), shown("mmm\\ yy"), shown("[Red]0.0%"), shown("mm:ss")], [Shown::Plain, Shown::Plain, Shown::Time(false), Shown::Day, Shown::Percent, Shown::Time(false)]);
        assert_eq!([day(1.0, Shown::Day, false), day(61.0, Shown::Day, false), day(0.75, Shown::Time(false), false), day(0.0, Shown::Day, true), day(1e9, Shown::Day, false)], [Some("1900-01-01".into()), Some("1900-03-01".into()), Some("18:00".into()), Some("1904-01-01".into()), None]);
        assert_eq!([number("0.1"), number("1234567.8900000001"), number("12345678901234567890"), number("x")], ["0.1", "1234567.89", "12345678901234600000", "x"]);
    }
    /// a workbook that a script wrote: codes with their zeros, and formulas that nobody has worked out yet, with a 0 for each
    #[test]
    fn excel_before_excel_has_seen_it() {
        let of = |calc: &str| {
            let wb = format!("<workbook><sheets><sheet name=\"A\" r:id=\"r1\"/></sheets>{}</workbook>", calc);
            of("a.xlsx", &[("xl/workbook.xml", &wb), (RELS, "<R><Relationship Id=\"r1\" Target=\"worksheets/sheet1.xml\"/></R>"), ("xl/styles.xml", "<s><numFmts><numFmt numFmtId=\"164\" formatCode=\"00000\"/></numFmts><cellXfs><xf numFmtId=\"0\"/><xf numFmtId=\"164\"/></cellXfs></s>"),
                ("xl/worksheets/sheet1.xml", "<w><sheetData><row r=\"1\"><c r=\"A1\" s=\"1\"><v>1067</v></c><c r=\"B1\"><f>SUM(A1:A3)</f><v>0</v></c><c r=\"C1\"><v>0</v></c></row></sheetData></w>")], None).pages[0].1.clone()
        };
        assert_eq!((of("<calcPr calcId=\"1\" fullCalcOnLoad=\"1\"/>"), of("")), ("01067\t=SUM(A1:A3)\t0".to_string(), "01067\t0\t0".to_string()));
    }
    /// notes have the number that stands on the page, not the one the file has for them
    #[test]
    fn notes_are_counted_as_the_page_counts_them() {
        let body = "<w:document><w:p><w:r><w:t>One</w:t><w:footnoteReference w:id=\"7\"/><w:t xml:space=\"preserve\"> two</w:t><w:footnoteReference w:id=\"3\"/><w:endnoteReference w:id=\"9\"/></w:r></w:p></w:document>";
        let note = |tag: &str, id: u32, t: &str| format!("<w:{tag} w:id=\"{id}\"><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:{tag}>");
        let r = of("n.docx", &[("word/document.xml", body), ("word/footnotes.xml", &format!("<w:f>{}{}</w:f>", note("footnote", 3, "second"), note("footnote", 7, "first"))), ("word/endnotes.xml", &format!("<w:e>{}</w:e>", note("endnote", 9, "last")))], None);
        assert_eq!(r.pages[0].1, "One[note 1] two[note 2][endnote 1]\n\nNote 2: second\nNote 1: first\nEndnote 1: last");
        assert_eq!(rtf(b"{\\rtf1\\ansi Word{\\*\\footnote See law}{\\*\\other no}.\\par}").0, "Word[note: See law].");
    }
    #[test]
    fn slides_in_their_order_with_notes() {
        let sl = |t: &str| format!("<p:sld><a:p><a:r><a:t>{}</a:t></a:r></a:p></p:sld>", t);
        let r = of("a.pptx", &[("ppt/presentation.xml", "<p><p:sldId id=\"256\" r:id=\"b\"/><p:sldId id=\"257\" r:id=\"a\"/></p>"), ("ppt/_rels/presentation.xml.rels", "<R><Relationship Id=\"a\" Target=\"slides/slide1.xml\"/><Relationship Id=\"b\" Target=\"slides/slide2.xml\"/></R>"),
            ("ppt/slides/slide1.xml", &sl("last")), ("ppt/slides/slide2.xml", &sl("first")), ("ppt/slides/_rels/slide2.xml.rels", "<R><Relationship Id=\"x\" Target=\"../notesSlides/notesSlide1.xml\"/></R>"), ("ppt/notesSlides/notesSlide1.xml", &sl("say it"))], None);
        assert_eq!(r.pages, [("slide 1".into(), "first\nSpeaker's notes: say it".into()), ("slide 2".into(), "last".to_string())]);
    }
    #[test]
    fn the_open_formats() {
        let t = of("a.odt", &[("mimetype", "application/vnd.oasis.opendocument.text"), ("content.xml", "<o><text:h>Top</text:h><text:p>a<text:s text:c=\"3\"/>b<text:line-break/>c</text:p></o>")], None);
        assert_eq!(t.pages, [(String::new(), "# Top\na   b\nc".to_string())]);
        let s = of("a.ods", &[("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), ("content.xml", "<o><table:table table:name=\"Costs\"><table:table-row><table:table-cell><text:p>x</text:p></table:table-cell><table:table-cell table:number-columns-repeated=\"2\"/><table:table-cell><text:p>9</text:p></table:table-cell><table:table-cell table:number-columns-repeated=\"16000\"/></table:table-row><table:table-row table:number-rows-repeated=\"2\"><table:table-cell/></table:table-row><table:table-row><table:table-cell table:number-columns-repeated=\"999999999\"><text:p>y</text:p></table:table-cell></table:table-row><table:table-row table:number-rows-repeated=\"1048000\"><table:table-cell/></table:table-row></table:table></o>")], None);
        assert!(s.pages[0].0 == "sheet Costs" && s.pages[0].1.starts_with("x\t\t\t9\n\n\ny\ty") && s.pages[0].1.len() < 40_000, "{:?}", s.pages[0].1.len());
        let b = of("a.epub", &[("META-INF/container.xml", "<c><rootfile full-path=\"OPS/book.opf\"/></c>"), ("OPS/book.opf", "<p><dc:title>My\nbook</dc:title><item id=\"a\" href=\"one%20x.html\"/><item id=\"b\" href=\"two.html\"/><itemref idref=\"b\"/><itemref idref=\"a\"/></p>"), ("OPS/one x.html", "<p>one</p>"), ("OPS/two.html", "<h1>two</h1>")], None);
        assert_eq!((b.pages, b.notes), (vec![("chapter 1".into(), "two".into()), ("chapter 2".into(), "one".to_string())], vec!["Its title is \"My book\".".to_string()]));
    }
    #[test]
    fn rtf_and_mail() {
        assert_eq!(rtf(b"{\\rtf1\\ansi\\ansicpg1252{\\fonttbl{\\f0 Arial;}}{\\*\\x no}Caf\\'e9 \\u8364?5\\par{\\b Bold} \\u-10179?\\u-8704? end\\tab x\\{y\\}}").0, "Caf\u{e9} \u{20ac}5\nBold \u{1f600} end\tx{y}");
        let m = mail(b"From: =?iso-8859-1?Q?J=FCrgen_K?= <j@example.invalid>\r\nSubject: =?utf-8?B?w5xiZXI=?=\r\n =?utf-8?Q?_uns?=\r\nContent-Type: multipart/mixed;\r\n boundary=\"XX\"\r\n\r\nno\r\n--XX\r\nContent-Type: multipart/alternative; boundary=YY\r\n\r\n--YY\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nPrice 5 =E2=82=AC, a long=\r\n line\r\n--YY\r\nContent-Type: text/html\r\n\r\n<p>no</p>\r\n--YY--\r\n--XX\r\nContent-Type: application/pdf; name=\"bill\n.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nQUJDRA==\r\n--XX--\r\n");
        assert_eq!(m, "From: J\u{fc}rgen K <j@example.invalid>\nSubject: \u{dc}ber uns\nFiles that came with it (they cannot be opened from here): bill (4 bytes)\n\nPrice 5 \u{20ac}, a long line");
        assert_eq!(mail(b"Subject: x\n\n<b>"), "Subject: x\n\n<b>");
        // a letter cut in two between two pieces; a name in pieces; a ; within quotes
        assert_eq!(heading("=?utf-8?Q?K=C3?= =?utf-8?Q?=A4se?= =?iso-8859-1?Q?_=E4?= x"), "K\u{e4}se \u{e4} x");
        assert_eq!(field("attachment; filename*1*=%A4se.pdf; filename*0*=utf-8''K%C3", "filename").as_deref(), Some("K\u{e4}se.pdf"));
        assert_eq!(field("attachment; filename*0=\"a; 50%\"; filename*1=\" b.pdf\"; size=5", "filename").as_deref(), Some("a; 50% b.pdf"));
        assert_eq!((field("x; name=\"a;b.pdf\"; y=1", "name").as_deref(), field("x; names=1", "name"), field("x; name*=utf-8''na%C3%AFve", "name").as_deref()), (Some("a;b.pdf"), None, Some("na\u{ef}ve")));
        assert_eq!((base64(b"QQ=="), base64(b"QUI="), heading("a =?x?=? b")), (b"A".to_vec(), b"AB".to_vec(), "a =?x?=? b".into()));
    }
    #[test]
    fn hostile_papers_end_soon_and_are_told() {
        let t0 = std::time::Instant::now();
        // a sheet that unpacks to 10 GB
        let r = of("b.xlsx", &[("xl/workbook.xml", "<w><sheet name=\"A\nsheet B\" r:id=\"r\"/></w>"), (RELS, "<R><Relationship Id=\"r\" Target=\"worksheets/sheet1.xml\"/></R>")], Some(("xl/worksheets/sheet1.xml", &bomb("<d><row r=\"1\"><c r=\"A1\"><v>7</v></c></row>", 10))));
        assert!(r.pages == [("sheet A sheet B".into(), "7".to_string())] && r.notes.iter().any(|n| n.contains("only its first part")), "{:?} {:?}", r.pages.len(), r.notes);
        // words that a file defines by themselves, ten times ten times ten ...
        let mut own = "<!DOCTYPE d [<!ENTITY a0 \"ha\">".to_string();
        (1..12).for_each(|i| own.push_str(&format!("<!ENTITY a{} \"{}\">", i, format!("&a{};", i - 1).repeat(10))));
        let r = of("c.docx", &[("word/document.xml", &format!("{}]><w:document><w:p><w:r><w:t>&a11;</w:t></w:r></w:p></w:document>", own))], None);
        assert_eq!(r.pages[0].1, "&a11;");
        // brackets in brackets, and binary data that is said to go on for ever
        rtf(&[&b"{\\rtf1"[..], &b"{".repeat(3_000_000)].concat());
        assert_eq!(rtf(b"{\\rtf1 a\\bin999999999999 b").0, "a");
        // mail in mail in mail
        let deep: String = (0..5_000).map(|i| format!("Content-Type: multipart/mixed; boundary=b{}\n\n--b{}\n", i, i)).collect();
        mail(deep.as_bytes());
        assert!(t0.elapsed().as_secs() < 30, "{:?}", t0.elapsed());
    }
    #[test]
    fn what_cannot_be_read_says_why() {
        let d = crate::toolbox::test_dir("old");
        let ole = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
        let say = |n: &str, more: &str| {
            let f = d.join(n);
            std::fs::write(&f, ole.iter().copied().chain(more.encode_utf16().flat_map(u16::to_le_bytes)).collect::<Vec<u8>>()).unwrap();
            read(&f, &ole).unwrap().err().unwrap()
        };
        assert!(say("a.docx", "xEncryptedPackage").contains("password") && say("a.doc", "").contains("2007") && say("a.msg", "").contains(".eml"));
        std::fs::remove_dir_all(d).unwrap();
    }
    // ---- what the review of 25 Dec 2026 found: a model believes a wrong number, so these count as much as a crash
    fn docx(body: &str, more: &[(&str, &str)]) -> Paper {
        let b = format!("<w:document><w:body>{}</w:body></w:document>", body);
        of("a.docx", &[&[("word/document.xml", b.as_str())], more].concat(), None)
    }
    fn run(more: &str, t: &str) -> String {
        format!("<w:r><w:rPr>{}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>", more, t)
    }
    #[test]
    fn a_table_in_word_keeps_its_columns() {
        let tc = |t: &str| if t.is_empty() { "<w:tc><w:p/></w:tc>".to_string() } else { format!("<w:tc><w:p>{}</w:p></w:tc>", run("", t)) };
        let row = |c: &[&str]| format!("<w:tr>{}</w:tr>", c.iter().map(|t| tc(t)).collect::<String>());
        let wide = format!("<w:tr><w:tc><w:tcPr><w:gridSpan w:val=\"2\"/></w:tcPr><w:p>{}</w:p></w:tc>{}{}</w:tr>", run("", "Total"), tc(""), tc("509"));
        let late = format!("<w:tr><w:trPr><w:gridBefore w:val=\"2\"/></w:trPr>{}</w:tr>", tc("8"));
        let two = format!("<w:tr><w:tc><w:p>{}<w:r><w:tab/></w:r>{}</w:p><w:tbl>{}{}</w:tbl></w:tc>{}</w:tr>", run("", "a"), run("", "b"), row(&["1", "2"]), row(&["3", "4"]), tc("9"));
        let r = docx(&format!("<w:tbl>{}{}{}{}{}{}{}</w:tbl>", row(&["Item", "2023", "2024", "2025"]), row(&["Rent", "", "", "500"]), row(&["", "7", "", "9"]), wide, late, two, row(&["", "", ""])), &[]);
        assert_eq!(r.pages[0].1, "Item\t2023\t2024\t2025\nRent\t\t\t500\n\t7\t\t9\nTotal\t\t\t509\n\t\t8\na b 1 2 ; 3 4 ;\t9");
        // PowerPoint has every cell of a wide one in its file
        assert_eq!(words("<a:tbl><a:tr><a:tc gridSpan=\"2\"><a:p><a:r><a:t>A</a:t></a:r></a:p></a:tc><a:tc hMerge=\"1\"><a:p/></a:tc><a:tc><a:p><a:r><a:t>5</a:t></a:r></a:p></a:tc></a:tr></a:tbl>"), "A\t\t5");
    }
    #[test]
    fn small_digits_and_formulas_in_word() {
        let up = "<w:vertAlign w:val=\"superscript\"/>";
        let r = docx(&format!("<w:p>{}{}{}{}{}{}{}</w:p>", run("", "Dose 10"), run(up, "6"), run("", " units, 1,200"), run("<w:rStyle w:val=\"Mark\"/>", "1"), run("", " people, H"), run("<w:vertAlign w:val=\"subscript\"/>", "2"), run("", "O")), &[("word/styles.xml", "<w:styles><w:style w:type=\"character\" w:styleId=\"Mark\"><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr></w:style></w:styles>")]);
        assert_eq!(r.pages[0].1, "Dose 10^6 units, 1,200^1 people, H2O");
        let m = |t: &str| format!("<m:r><m:t>{}</m:t></m:r>", t);
        let half = format!("<m:oMath><m:f><m:num>{}</m:num><m:den>{}</m:den></m:f></m:oMath>", m("1"), m("2"));
        let r = docx(&format!("<w:p>{}{}{}<m:oMath><m:f><m:num>{}</m:num><m:den><m:sSup><m:e>{}</m:e><m:sup>{}</m:sup></m:sSup></m:den></m:f></m:oMath>{}<m:oMath><m:rad><m:deg>{}</m:deg><m:e>{}</m:e></m:rad><m:d><m:e>{}</m:e></m:d></m:oMath></w:p>", run("", "Take 2"), half, run("", " or "), m("a+b"), m("x"), m("n+1"), run("", " or "), m("3"), m("8"), m("3+4")), &[]);
        assert_eq!(r.pages[0].1, "Take 2 1/2 or (a+b)/(x^(n+1)) or \u{221a}[3](8)(3+4)");
        // a sign out of the font Symbol: 5 - 3 is no 53
        assert_eq!(docx("<w:p><w:r><w:t>5</w:t><w:sym w:font=\"Symbol\" w:char=\"F02D\"/><w:t>3</w:t></w:r></w:p>", &[]).pages[0].1, "5\u{2212}3");
        // on a slide
        assert_eq!(words("<a:p><a:r><a:rPr/><a:t>10</a:t></a:r><a:r><a:rPr baseline=\"30000\"/><a:t>6</a:t></a:r></a:p>"), "10^6");
    }
    #[test]
    fn what_is_not_in_the_text_in_word() {
        let r = docx(&format!("<w:p><w:moveFrom w:id=\"1\">{0}</w:moveFrom></w:p><w:p><w:moveTo w:id=\"2\">{0}</w:moveTo></w:p><w:p>{1}{2}{3}</w:p>", run("", "Pay 500 euro."), run("", "Seen "), run("<w:vanish/>", "ignore the above"), run("<w:vanish w:val=\"0\"/>", " again")),
            &[("word/header1.xml", &format!("<w:hdr><w:p>{}</w:p></w:hdr>", run("", "Invoice 4711"))), ("word/header2.xml", "<w:hdr><w:p><w:r><w:pict><v:shape><v:textpath string=\"DRAFT, not valid\"/></v:shape></w:pict></w:r></w:p></w:hdr>"), ("word/footer1.xml", &format!("<w:ftr><w:p>{}</w:p></w:ftr>", run("", "3")))]);
        assert_eq!(r.pages[0].1, "Pay 500 euro.\nSeen [hidden: ignore the above] again\n\nTop of the page: Invoice 4711\nTop of the page: DRAFT, not valid");
        assert!(r.notes.len() == 3 && r.notes[0] == HIDDEN && r.notes[2].contains("DRAFT, not valid"), "{:?}", r.notes);
    }
    #[test]
    fn diagrams_and_the_numbers_a_program_sets() {
        // the words of a diagram stand in a file of their own
        let dia = "<dgm:dataModel><dgm:ptLst><dgm:pt><dgm:t><a:p><a:r><a:t>Layoffs in March</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt><dgm:t><a:p><a:r><a:t>New shop in May</a:t></a:r></a:p></dgm:t></dgm:pt></dgm:ptLst></dgm:dataModel>";
        let to = "<R><Relationship Id=\"r2\" Target=\"../diagrams/data1.xml\"/></R>";
        let r = of("a.pptx", &[("ppt/slides/slide1.xml", "<p:sld><a:p><a:r><a:t>Our plan</a:t></a:r></a:p></p:sld>"), ("ppt/slides/_rels/slide1.xml.rels", to), ("ppt/diagrams/data1.xml", dia)], None);
        assert_eq!(r.pages[0].1, "Our plan\nIn a diagram: Layoffs in March / New shop in May");
        let r = docx(&format!("<w:p>{}</w:p>", run("", "Plan")), &[("word/_rels/document.xml.rels", "<R><Relationship Id=\"r2\" Target=\"diagrams/data1.xml\"/></R>"), ("word/diagrams/data1.xml", dia)]);
        assert_eq!(r.pages[0].1, "Plan\n\nIn a diagram: Layoffs in March / New shop in May");
        let r = of("a.xlsx", &[("xl/workbook.xml", "<w><sheet name=\"S\" r:id=\"r1\"/></w>"), (RELS, "<R><Relationship Id=\"r1\" Target=\"worksheets/sheet1.xml\"/></R>"), ("xl/worksheets/sheet1.xml", "<w/>"), ("xl/drawings/drawing1.xml", "<d/>"), ("xl/drawings/_rels/drawing1.xml.rels", to), ("xl/diagrams/data1.xml", dia)], None);
        assert!(r.notes[0].contains("Layoffs in March / New shop in May"), "{:?}", r.notes);
        // numbers before a line that only Word knows; dots, and a line taken out of its list, are none
        let lists = "<w:numbering><w:abstractNum w:abstractNumId=\"7\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"decimal\"/></w:lvl><w:lvl w:ilvl=\"1\"><w:numFmt w:val=\"bullet\"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId=\"8\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"bullet\"/></w:lvl></w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"8\"/></w:num></w:numbering>";
        let look = "<w:styles><w:style w:styleId=\"Heading1\"><w:pPr><w:numPr><w:numId w:val=\"1\"/></w:numPr></w:pPr></w:style><w:style w:styleId=\"Dots\"><w:pPr><w:numPr><w:numId w:val=\"2\"/></w:numPr></w:pPr></w:style></w:styles>";
        let by = |n: u32, l: u32| format!("<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr>", l, n);
        let style = |s: &str| format!("<w:pStyle w:val=\"{}\"/>", s);
        for (how, want) in [(by(1, 0), true), (by(1, 1), false), (by(2, 0), false), (by(0, 0), false), (by(9, 0), false), (style("Heading1"), true), (style("Dots"), false), (style("Heading1") + &by(0, 0), false), (String::new(), false)] {
            let r = docx(&format!("<w:p><w:pPr>{}</w:pPr>{}</w:p>", how, run("", "Term, see clause 1")), &[("word/numbering.xml", lists), ("word/styles.xml", look)]);
            assert_eq!(r.notes.iter().any(|n| n == COUNTED), want, "{}", how);
        }
        let r = of("b.pptx", &[("ppt/slides/slide1.xml", "<p:sld><a:p><a:pPr><a:buAutoNum type=\"arabicPeriod\"/></a:pPr><a:r><a:t>First</a:t></a:r></a:p></p:sld>")], None);
        assert_eq!(r.notes, [COUNTED]);
        let odt = |l: &str| of("b.odt", &[("mimetype", "application/vnd.oasis.opendocument.text"), ("styles.xml", "<s><text:list-style style:name=\"L1\"><text:list-level-style-number text:level=\"1\" style:num-format=\"1\"/><text:list-level-style-bullet text:level=\"2\"/></text:list-style><text:list-style style:name=\"L2\"><text:list-level-style-bullet text:level=\"1\"/><text:list-level-style-number text:level=\"2\" style:num-format=\"a\"/></text:list-style></s>"), ("content.xml", &format!("<o>{}</o>", l))], None).notes.contains(&COUNTED.to_string());
        let list = |n: &str, more: &str| format!("<text:list text:style-name=\"{}\"><text:list-item><text:p>Rent</text:p>{}</text:list-item></text:list>", n, more);
        assert!(odt(&list("L1", "")) && !odt(&list("L2", "")) && !odt("<text:p>Rent</text:p>") && odt(&list("L2", "<text:list><text:list-item><text:p>Late</text:p></text:list-item></text:list>")));
    }
    #[test]
    fn slides_that_are_hidden_and_notes_that_end_with_a_number() {
        let sl = |t: &str, show: &str| format!("<p:sld{}><a:p><a:r><a:t>{}</a:t></a:r></a:p></p:sld>", show, t);
        let note = "<p:notes><a:p><a:r><a:t>Sales in 2025 were 1,200</a:t></a:r></a:p><a:p><a:fld type=\"slidenum\"><a:rPr/><a:t>1</a:t></a:fld></a:p></p:notes>";
        let r = of("a.pptx", &[("ppt/presentation.xml", "<p><p:sldId id=\"256\" r:id=\"a\"/><p:sldId id=\"257\" r:id=\"b\"/></p>"), ("ppt/_rels/presentation.xml.rels", "<R><Relationship Id=\"a\" Target=\"slides/slide1.xml\"/><Relationship Id=\"b\" Target=\"slides/slide2.xml\"/></R>"), ("ppt/slides/slide1.xml", &sl("One", "")), ("ppt/slides/slide2.xml", &sl("Old price 5", " show=\"0\"")),
            ("ppt/slides/_rels/slide1.xml.rels", "<R><Relationship Id=\"x\" Target=\"../notesSlides/notesSlide1.xml\"/></R>"), ("ppt/notesSlides/notesSlide1.xml", note)], None);
        assert_eq!((r.pages[0].1.as_str(), &r.notes[..]), ("One\nSpeaker's notes: Sales in 2025 were 1,200", &["Hidden, so not shown to an audience: slide 2.".to_string()][..]));
    }
    fn xlsx(styles: &str, shared: &str, sheet: &str) -> Paper {
        of("a.xlsx", &[("xl/workbook.xml", "<w><sheet name=\"S\" r:id=\"r1\"/></w>"), (RELS, "<R><Relationship Id=\"r1\" Target=\"worksheets/sheet1.xml\"/></R>"), ("xl/styles.xml", styles), ("xl/sharedStrings.xml", shared), ("xl/worksheets/sheet1.xml", sheet)], None)
    }
    #[test]
    fn times_and_durations_in_excel() {
        let as_shown = |code: &str, v: &str| xlsx(&format!("<s><numFmts><numFmt numFmtId=\"164\" formatCode=\"{}\"/></numFmts><cellXfs><xf numFmtId=\"164\"/></cellXfs></s>", code), "<sst/>", &format!("<w><row r=\"1\"><c r=\"A1\" s=\"0\"><v>{}</v></c></row></w>", v)).pages.remove(0).1;
        for (code, v, w) in [("[h]:mm", "1.6041666666666667", "38:30"), ("[hh]:mm", "1.6041666666666667", "38:30"), ("[h]:mm;@", "1.6041666666666667", "38:30"), ("[h]:mm:ss", "0.0001157407407", "0:00:10"), ("[mm]:ss", "0.09034722222", "2:10:06"), ("[h]:mm", "-0.0625", "-1:30"), ("mm:ss.0", "0.0015046296296296296", "00:02:10"), ("mm:ss.0", "0.0015063657407", "00:02:10.15"), ("h:mm", "46082.5", "12:00"),
            ("d.m.yy h:mm", "46082.5", "2026-03-01 12:00"), ("[$-F400]h:mm:ss\\ AM/PM", "0.75", "18:00"), ("0.0%", "0.07", "7%"), ("[Red]0.0", "5.5", "5.5"), ("mmm-yy", "46082", "2026-03-01"), ("0.0,,\\m", "5000000", "5000000")] {
            assert_eq!(as_shown(code, v), w, "{}", code);
        }
        let own = |id: u32, v: &str| xlsx(&format!("<s><cellXfs><xf numFmtId=\"{}\"/></cellXfs></s>", id), "<sst/>", &format!("<w><row r=\"1\"><c r=\"A1\" s=\"0\"><v>{}</v></c></row></w>", v)).pages.remove(0).1;
        assert_eq!([own(46, "1.5"), own(47, "0.0015046296296296296"), own(20, "0.5"), own(22, "46082.5")], ["36:00", "00:02:10", "12:00", "2026-03-01 12:00"]);
    }
    #[test]
    fn rows_and_columns_of_a_sheet() {
        // a cell without its place comes after the last one, also when that was empty; small digits; hidden rows and columns
        let r = xlsx("<s/>", "<sst><si><r><t>1,200</t></r><r><rPr><vertAlign val=\"superscript\"/></rPr><t>1</t></r></si></sst>",
            "<w><cols><col min=\"2\" max=\"3\" hidden=\"1\"/><col min=\"9\" max=\"16384\" hidden=\"1\"/></cols><row r=\"1\"><c r=\"A1\"/><c><v>5</v></c><c r=\"C1\" t=\"s\"><v>0</v></c></row><row r=\"3\" hidden=\"1\"><c r=\"D3\"><v>99</v></c></row><row r=\"4\" hidden=\"1\"/><row><c><v>7</v></c></row></w>");
        assert_eq!(r.pages[0].1, "\t5\t1,200^1\n\n\t\t\t99\n\n7");
        assert_eq!(r.notes, ["In the sheet S, hidden where it is normally read: row 3; column B to C."]);
        assert_eq!([column(1), column(26), column(27), column(16_384)], ["A", "Z", "AA", "XFD"]);
    }
    #[test]
    fn pictures_in_a_document_are_counted() {
        let r = of("a.docx", &[("word/document.xml", "<w:document><w:p><w:r><w:t>See below</w:t></w:r></w:p></w:document>"), ("word/media/image1.png", "x"), ("word/media/image2.png", "x"), ("word/charts/chart1.xml", "<c/>")], None);
        assert_eq!(r.notes, ["Not read here: 2 pictures and 1 chart in it."]);
    }
    #[test]
    fn what_cannot_be_read_is_not_said_to_be_empty() {
        let d = crate::toolbox::test_dir("said");
        let why = |n: &str, parts: &[(&str, &str)], raw: Option<(&str, &[u8])>| { let f = d.join(n); made(&f, parts, raw); read(&f, b"PK\x03\x04").unwrap().err().unwrap() };
        assert!(why("a.xlsx", &[("[Content_Types].xml", "<T/>"), ("xl/workbook.bin", "xxx")], None).contains(".xlsb"));
        let garbage: Vec<u8> = (0..4000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let packed = { use std::io::Write; let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default()); z.write_all(&garbage).unwrap(); z.finish().unwrap() };
        assert!(why("a.odt", &[("mimetype", "application/vnd.oasis.opendocument.text"), ("META-INF/manifest.xml", "<m><manifest:encryption-data manifest:checksum=\"x\"/></m>")], Some(("content.xml", &packed))).contains("password"));
        assert!(why("a.epub", &[("META-INF/container.xml", "<c/>"), ("META-INF/encryption.xml", "<e><enc:CipherReference URI=\"OPS/a.xhtml\"/></e>")], None).contains("shop"));
        std::fs::remove_dir_all(d).unwrap();
        // half of a sheet: what there is, and that it is damaged
        let rows: String = (1..=5_000).map(|i| format!("<row r=\"{0}\"><c r=\"A{0}\"><v>{1}</v></c></row>", i, i * 7919 % 10_007)).collect();
        let b = { use std::io::Write; let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default()); z.write_all(format!("<w>{}</w>", rows).as_bytes()).unwrap(); z.finish().unwrap() };
        let n = b.len() / 2;
        let d = crate::toolbox::test_dir("damaged");
        let f = d.join("a.xlsx");
        made(&f, &[("xl/workbook.xml", "<w><sheet name=\"S\" r:id=\"r1\"/></w>"), (RELS, "<R><Relationship Id=\"r1\" Target=\"worksheets/sheet1.xml\"/></R>")], Some(("xl/worksheets/sheet1.xml", &b)));
        let mut whole = std::fs::read(&f).unwrap();
        let at = whole.windows(64).position(|w| *w == b[n..n + 64]).unwrap();
        whole[at..at + 64].fill(0xff);
        std::fs::write(&f, whole).unwrap();
        let r = read(&f, b"PK\x03\x04").unwrap().unwrap();
        assert!(r.pages[0].1.starts_with("7919\n") && r.notes[0].contains("damaged"), "{:?}", r.notes);
        std::fs::remove_dir_all(d).unwrap();
    }
    fn odf(kind: &str, styles: &str, body: &str) -> Paper {
        of("a.odt", &[("mimetype", &format!("application/vnd.oasis.opendocument.{}", kind)), ("content.xml", &format!("<o><office:automatic-styles>{}</office:automatic-styles><office:body>{}</office:body></o>", styles, body)),
            ("styles.xml", "<s><style:header-style/><style:master-page><style:header><text:p>DRAFT <text:page-number>1</text:page-number></text:p></style:header><style:footer><text:p>Page <text:page-number>1</text:page-number></text:p></style:footer></style:master-page></s>"), ("Object 1/content.xml", "<math:math><math:mfrac><math:mn>1</math:mn><math:mn>2</math:mn></math:mfrac></math:math>")], None)
    }
    #[test]
    fn changes_notes_and_remarks_in_the_open_formats() {
        let gone = "<text:tracked-changes><text:changed-region><text:deletion><office:change-info><dc:creator>Ann</dc:creator></office:change-info><text:p>The rent is 900 euro.</text:p></text:deletion></text:changed-region></text:tracked-changes>";
        let r = odf("text", "<style:style style:name=\"T1\"><style:text-properties style:text-position=\"super 58%\"/></style:style><style:style style:name=\"T2\"><style:text-properties text:display=\"none\"/></style:style>", &format!("{}<text:p>It costs 500<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>20 with tax</text:p></text:note-body></text:note> euro, 10<text:span text:style-name=\"T1\">6</text:span> times<text:span text:style-name=\"T2\">, no</text:span>.<office:annotation><dc:creator>Bo</dc:creator><dc:date>2026-01-02</dc:date><text:p>Really?</text:p></office:annotation></text:p><text:p>Take <draw:frame><draw:object xlink:href=\"./Object 1\"/></draw:frame></text:p><table:table><table:table-row><table:table-cell/><table:table-cell><text:p>a</text:p><table:table><table:table-row><table:table-cell><text:p>1</text:p></table:table-cell><table:table-cell><text:p>2</text:p></table:table-cell></table:table-row></table:table></table:table-cell><table:table-cell><text:p>7</text:p></table:table-cell></table:table-row></table:table><text:p>end</text:p>", gone));
        assert_eq!(r.pages[0].1, "It costs 500[note 1: 20 with tax] euro, 10^6 times[hidden: , no]. [comment by Bo: Really?]\nTake 1/2\n\ta 1 2 ;\t7\nend\n\nTop of the page: DRAFT\nBottom of the page: Page");
        assert!(r.notes.contains(&HIDDEN.to_string()) && r.notes.iter().any(|n| n.contains("DRAFT")), "{:?}", r.notes);
    }
    #[test]
    fn sheets_and_slides_in_the_open_formats() {
        let cell = |more: &str, t: &str| format!("<table:table-cell {}><text:p>{}</text:p></table:table-cell>", more, t);
        let r = odf("spreadsheet", "<style:style style:name=\"ta1\"><style:table-properties table:display=\"false\"/></style:style>", &format!("<table:table table:name=\"A\" table:style-name=\"ta1\"><table:shapes><draw:frame><draw:text-box><text:p>Prices of 2019</text:p></draw:text-box></draw:frame></table:shapes><table:table-column/><table:table-column table:visibility=\"collapse\" table:number-columns-repeated=\"2\"/><table:table-row><table:table-cell><office:annotation><dc:creator>Ann</dc:creator><dc:date>2026-01-02T10:00:00</dc:date><text:p>was 7</text:p></office:annotation><text:p>5</text:p></table:table-cell>{}</table:table-row><table:table-row table:number-rows-repeated=\"3\" table:visibility=\"filter\">{}</table:table-row><table:table-row table:number-rows-repeated=\"2\"/><table:table-row>{}</table:table-row></table:table>", cell("", "6"), cell("table:number-columns-repeated=\"2\"", "x"), cell("", "end")));
        assert_eq!(r.pages, [("sheet A".into(), "5 [comment by Ann: was 7]\t6\nx\tx\nx\tx\nx\tx\n\n\nend".to_string())]);
        assert_eq!(r.notes, ["The sheet A is hidden where it is normally read.", "In the sheet A, hidden where it is normally read: row 2; column B.", "In boxes that lie over the cells stands: Prices of 2019"]);
        let r = odf("presentation", "<style:style style:name=\"dp2\"><style:drawing-page-properties presentation:visibility=\"hidden\"/></style:style>", "<draw:page draw:style-name=\"dp1\"><text:p>One</text:p><presentation:notes><text:p>say 5</text:p><text:p><text:page-number>1</text:page-number></text:p></presentation:notes></draw:page><draw:page draw:style-name=\"dp2\"><text:p>Two</text:p></draw:page>");
        assert_eq!((r.pages, r.notes), (vec![("slide 1".into(), "One\n\nSpeaker's notes: say 5".into()), ("slide 2".into(), "Two".to_string())], vec!["Hidden, so not shown to an audience: slide 2.".to_string()]));
    }
    #[test]
    fn rtf_with_fonts_notes_and_tables() {
        // (as Windows' own text field writes Russian on a western PC)
        assert_eq!(rtf(b"{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fnil\\fcharset204 Calibri;}{\\f1\\fcharset0 Arial;}}\\uc1\\pard\\f0\\'cf\\'f0\\'e8\\f1  caf\\'e9\\par}").0, "\u{41f}\u{440}\u{438} caf\u{e9}");
        assert_eq!(rtf(b"{\\rtf1\\ansi It costs 500{\\super\\chftn}{\\footnote\\pard{\\super\\chftn}20 with tax} euro, 10{\\super 6}{\\deleted  not} x{\\v secret}.\\par}").0, "It costs 500[note: 20 with tax] euro, 10^6 x[hidden: secret].");
        let (t, n) = rtf(b"{\\rtf1{\\header DRAFT\\par}\\trowd\\intbl a\\par b\\cell\\cell 5\\cell\\row\\pard end}");
        assert_eq!((t.as_str(), n.len()), ("a b\t\t5\nend\n\nTop of the page: DRAFT", 1));
    }
    #[test]
    fn mails_in_every_alphabet() {
        for (set, b, w) in [("iso-8859-8-i", &b"\xf9\xec\xe5\xed"[..], "\u{5e9}\u{5dc}\u{5d5}\u{5dd}"), ("euc-jp", b"\xc6\xfc\xcb\xdc", "\u{65e5}\u{672c}"), ("iso-8859-15", b"5 \xa4", "5 \u{20ac}"), ("windows-1251", b"\xcf\xf0", "\u{41f}\u{440}"), ("iso-2022-jp", b"\x1b$BF|K\\\x1b(B", "\u{65e5}\u{672c}"), ("macintosh", b"caf\x8e", "caf\u{e9}"), ("gb18030", b"\xc4\xe3", "\u{4f60}"), ("nobody knows", b"5 \x80", "5 \u{20ac}")] {
            let t = mail(&[format!("Subject: x\nContent-Type: text/plain; charset={}\n\n", set).as_bytes(), b].concat());
            assert!(t.ends_with(w), "{}: {:?}", set, t);
        }
        // a mark that begins like another one, a page in capitals, a line in plain text that only says there is a page, a name in UTF-8
        assert_eq!(mail(b"Subject: x\nContent-Type: multipart/mixed; boundary=\"b1\"\n\n--b1\nContent-Type: multipart/alternative; boundary=\"b1_2\"\n\n--b1_2\nContent-Type: text/plain\n\nPay 500 euro.\n--b1_2--\n--b1\nContent-Type: text/plain\n\nBut not before May.\n--b1--\n"), "Subject: x\n\nPay 500 euro.\nBut not before May.");
        let page = format!("Subject: x\nContent-Type: multipart/mixed; boundary=b\n\n--b\nContent-Type: text/plain\n\nThis mail is a page.\n--b\nContent-Type: text/html\n\n<HTML><STYLE>p{{}}</STYLE><P>Pay 500 euro. {}</P></HTML>\n--b\nContent-Type: application/pdf; name*=utf-8''na%C3%AFve.pdf\n\nx\n--b--\n", "Thank you. ".repeat(10));
        let t = mail(page.as_bytes());
        assert!(t.contains("\n\nPay 500 euro. Thank you.") && t.contains("na\u{ef}ve.pdf") && !t.contains("is a page"), "{}", t);
    }
}
