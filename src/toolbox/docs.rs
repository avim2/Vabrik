// open_document: any document, page by page, for a model that can only read plain text (owner, 25 Dec 2026). PDF, Word, Excel,
// PowerPoint, OpenDocument, e-books, RTF, saved mail, the words in a picture and those said in a recording.
//
// The words are taken out once (papers.rs; pdftotext for a PDF) and kept, by what is in the file, so a second look costs
// nothing. A page of a PDF without words is a picture: it is drawn and read by Windows' own text recognition when somebody
// wants to see it, not before. text_of() is the same for the other tools of the toolbox, without what takes long.
//
// Kept where: for a file attached to a chat beside it, so that it goes with the chat; for any other in <state>\texts, at most
// KEEP_MB and KEEP_DAYS; for a file that must stay on this PC nowhere, so that nothing of it is left when the owner deletes it.
use super::papers::{MOST, Pages};
use super::run::{End, Limits, run_closed};
use super::said::{self, Said};
use super::{Answer, Found, Here, Part, Tool, apart, closed, ending, given, layout};
use crate::attach::clock;
use crate::util::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub static TOOL: Tool = Tool {
    name: "open_document",
    label: "Open documents",
    about: "Read a document that is not plain text: PDF, Word, Excel, PowerPoint, OpenDocument, e-book, RTF, saved mail, the words in a picture and those said in a recording. You get as many pages, sheets or slides as fit, with how to read on. With find you get only the places where those words stand and their pages: start with that in a long document.",
    parts: &[
        Part { name: "file", kind: "string", about: "Name of an attached file, or its path in your folder", must: true, only: &[] },
        Part { name: "part", kind: "string", about: "What to read: a page, slide or sheet (3, 3-5, Prices), or what the last answer said to read on", must: false, only: &[] },
        Part { name: "find", kind: "string", about: "Words to look for in it", must: false, only: &[] },
    ],
    writes: "",
    fits: |h| h.seen.iter().any(|f| { let e = ending(&f.path); PAPERS.contains(&e.as_str()) || said::RECORDINGS.contains(&e.as_str()) || !h.sees() && PICTURES.contains(&e.as_str()) }),
    run: open,
};
/// documents by the end of their name
pub const PAPERS: [&str; 16] = ["pdf", "docx", "docm", "dotx", "xlsx", "xlsm", "xltx", "pptx", "pptm", "ppsx", "odt", "ods", "odp", "epub", "rtf", "eml"];
pub const PICTURES: [&str; 11] = ["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "heic", "heif", "avif"];

/// the most pages of a PDF that are read
const PAGES: usize = 5_000;
/// of a plain text at most so much is read
const TEXT: u64 = 20 << 20;
/// how long one answer may look at pages that are pictures
const LOOK: Duration = Duration::from_secs(40);
/// a longer line is cut
const LINE: usize = 4_000;
/// a page of a PDF with fewer letters may be a picture with a line stamped on it (apart.rs looks); with fewer than NONE it is one
const FEW: usize = 400;
const NONE: usize = 20;
const KEEP_MB: u64 = 500;
const KEEP_DAYS: u64 = 30;

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Doc {
    /// "PDF", "Word file"
    pub kind: String,
    /// what a page is called
    pub unit: String,
    pub pages: Pages,
    /// how many there are, when not all of them were read
    pub total: usize,
    /// pages without words nobody looked at yet
    pub todo: Vec<usize>,
    /// pages that were read as pictures
    pub looked: Vec<usize>,
    pub notes: Vec<String>,
    /// its words could not be taken out: the program for that was missing or broke off. Next time it is tried again
    #[serde(default)]
    pub unsure: bool,
    /// pages that could not be read as pictures now, with what stood there before. Next time they are tried again
    #[serde(skip)]
    pub failed: Vec<(usize, String)>,
}
impl Doc {
    /// as it is kept: what went wrong this time is no word of the document
    fn to_keep(&self) -> Doc {
        let mut d = self.clone();
        for (i, own) in d.failed.drain(..) {
            d.pages[i].1 = own;
            d.todo.push(i);
        }
        d.todo.sort_unstable();
        d
    }
}

/// the words of a document, page by page, for the other tools. What takes long is left out: a page or a file that is a picture has
/// its words only if somebody opened it before, and so has a recording. With it, how many of its pages are pictures that nobody has read yet
pub fn text_of(cfg: &Config, p: &Path, stop: &dyn Fn() -> bool) -> Result<(Pages, usize), String> {
    let d = prepared(cfg, p, true, stop)?;
    let blank = d.todo.iter().filter(|i| d.pages.get(**i).is_some_and(|x| letters(&x.1) < NONE)).count();
    Ok((d.pages, blank))
}

// ------------------------------------------------------------------------------------------------ taking the words out, and keeping them

/// where the words of this file are kept (None: nowhere)
pub fn kept(cfg: &Config, p: &Path, what: &str) -> Option<PathBuf> {
    let att = crate::attach::dir(cfg);
    if inside(p, &att) {
        return p.parent().filter(|d| !same_path(d, &att)).map(|d| d.join(format!("{}.json", what)));
    }
    if crate::attach::stays(cfg, p) || copied(cfg, p).is_some_and(|o| o.is_none_or(|o| crate::attach::stays(cfg, &o))) {
        return None;
    }
    // (the 3: how the words are taken out. A better way gets the next number)
    Some(cfg.state_dir.join("texts").join(format!("{}-{}3.json", mark(p)?, what)))
}
/// a role works in a copy of the project (a worktree in Vabrik's own state folder), so the place of its files says nothing about where they
/// are from. None: it lies in no such copy; else the file it is a copy of, if that can be told
fn copied(cfg: &Config, p: &Path) -> Option<Option<PathBuf>> {
    let all = cfg.state_dir.join("worktrees");
    if !inside(p, &all) {
        return None;
    }
    let top = p.ancestors().skip(1).take_while(|d| inside(d, &all)).find(|d| d.join(".git").is_file());
    let of = |top: &Path| {
        // ("gitdir: C:/work/shop/.git/worktrees/sub-1")
        let t = std::fs::read_to_string(top.join(".git")).ok()?;
        let git = Path::new(t.trim().strip_prefix("gitdir:")?.trim()).ancestors().find(|d| d.file_name().is_some_and(|n| n == ".git"))?.to_path_buf();
        Some(git.parent()?.join(p.strip_prefix(top).ok()?))
    };
    Some(top.and_then(of))
}
/// a number for what is in a file; of a very large one its size, its time and pieces from all over it
pub(super) fn mark(p: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Seek, SeekFrom};
    const PIECE: u64 = 1 << 20;
    let mut f = super::opened::the(p).ok()?;
    let m = f.metadata().ok()?;
    let mut h = Sha256::new();
    let mut b = vec![];
    if m.len() <= 64 * PIECE {
        f.read_to_end(&mut b).ok()?;
        h.update(&b);
    } else {
        h.update(m.len().to_le_bytes());
        h.update(format!("{:?}", m.modified().ok()?));
        for i in 0..32 {
            b.clear();
            f.seek(SeekFrom::Start((m.len() - PIECE) / 31 * i)).ok()?;
            (&mut f).take(PIECE).read_to_end(&mut b).ok()?;
            h.update(&b);
        }
    }
    Some(h.finalize().iter().take(20).map(|b| format!("{:02x}", b)).collect())
}
pub(super) fn again<T: serde::de::DeserializeOwned>(place: Option<&Path>) -> Option<T> {
    let d = serde_json::from_slice(&std::fs::read(place?).ok()?).ok()?;
    // (used: it is not swept)
    if let Ok(f) = std::fs::File::options().write(true).open(place?) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
    Some(d)
}
pub(super) fn keep(to: Option<&Path>, d: &impl Serialize) {
    if let Some(f) = to {
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(f));
        // (whole or not at all: another chat may read it in this moment)
        let part = f.with_extension(format!("{}.part", rand_hex(4)));
        if std::fs::write(&part, serde_json::to_vec(d).unwrap_or_default()).and_then(|_| std::fs::rename(&part, f)).is_err() {
            let _ = std::fs::remove_file(part);
        }
    }
}
/// when Vabrik starts: what nobody opened for a month, and the oldest above KEEP_MB
pub fn sweep(cfg: &Config) {
    let mut l: Vec<(std::time::SystemTime, u64, PathBuf)> = std::fs::read_dir(cfg.state_dir.join("texts")).into_iter().flatten().flatten().filter_map(|e| { let m = e.metadata().ok()?; Some((m.modified().ok()?, m.len(), e.path())) }).collect();
    l.sort_by(|a, b| b.0.cmp(&a.0));
    let mut all = 0;
    for (at, size, p) in l {
        all += size;
        if all > KEEP_MB << 20 || at.elapsed().is_ok_and(|d| d.as_secs() > KEEP_DAYS * 86_400) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// the words of a file, from the last time or taken out now. `quick`: without what takes long
fn prepared(cfg: &Config, p: &Path, quick: bool, stop: &dyn Fn() -> bool) -> Result<Doc, String> {
    let mut head = vec![0u8; 8192];
    let n = super::opened::the(p).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).map_err(|e| e.to_string())?;
    head.truncate(n);
    let kind = crate::attach::kind_of(p, &head);
    if kind == "text" {
        return plain_text(p);
    }
    if kind == "media" {
        // (nobody has to wait for it here: open() starts it)
        let s: Said = again(kept(cfg, p, "said").as_deref()).ok_or("nobody has had it written down yet")?;
        return Ok(recording(&s, false));
    }
    let place = kept(cfg, p, "pages");
    let was: Option<Doc> = again(place.as_deref());
    if let Some(d) = was.as_ref().filter(|d| !d.unsure) {
        return Ok(d.clone());
    }
    let d = match kind {
        "pdf" => pdf(cfg, p, stop)?,
        "picture" if quick => return Err("it is a picture".into()),
        "picture" => {
            let (t, w, h, n) = apart::picture_words(p, stop)?;
            let notes = if n > 1 { vec![format!("It has {} pictures in it; only the first was read.", group(n as u64))] } else { vec![] };
            Doc { kind: format!("picture, {} x {} points", group(w as u64), group(h as u64)), pages: vec![(String::new(), t)], notes, ..Doc::default() }
        }
        _ => match apart::paper(p, stop)? {
            Some((_, _, l, _)) if l.is_empty() => return Err("no words were found in it".into()),
            Some((kind, unit, l, notes)) => Doc { pages: l.into_iter().map(|(n, t)| (n, if unit == "sheet" { t } else { wrap(t) })).collect(), kind, unit, notes, ..Doc::default() },
            None => return Err("this kind of file cannot be read here".into()),
        },
    };
    // (still not: what was read of its pages as pictures counts)
    if let Some(w) = was.filter(|_| d.unsure) {
        return Ok(w);
    }
    keep(place.as_deref(), &d);
    Ok(d)
}
fn recording(s: &Said, film: bool) -> Doc {
    let mut notes = vec![];
    if !s.whole {
        notes.push(format!("So far the first {} are written down; the work goes on. Ask again in a minute for the rest.", clock(s.upto)));
    }
    if film {
        notes.push("To see the picture at a moment, use look_closer with that time as part.".into());
    }
    let what = if s.words.is_empty() { "nobody speaks in it".into() } else { format!("what is said in it (language: {})", s.lang) };
    Doc { kind: format!("recording, {} long, {}", clock(s.secs), what), pages: vec![(String::new(), said::told(s))], notes, ..Doc::default() }
}
fn plain_text(p: &Path) -> Result<Doc, String> {
    let size = std::fs::metadata(p).map_err(|e| e.to_string())?.len();
    let mut b = vec![];
    super::opened::the(p).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, TEXT), &mut b)).map_err(|e| e.to_string())?;
    if size > TEXT {
        super::zip::whole_letters(&mut b);
    }
    let notes = if size > TEXT { vec![format!("It has {}; only the first {} can be read here.", crate::attach::size(size), crate::attach::size(TEXT))] } else { vec![] };
    Ok(Doc { kind: "text".into(), pages: vec![(String::new(), crate::attach::decode(&b))], notes, ..Doc::default() })
}
/// a paragraph is one line in these files: a long one becomes several, so that one can read on in the middle of it
fn wrap(t: String) -> String {
    const LONG: usize = 1_000;
    if t.lines().all(|l| l.len() <= LONG) {
        return t;
    }
    let mut out = String::with_capacity(t.len() + t.len() / LONG);
    for l in t.lines() {
        let mut r = l;
        while r.len() > LONG {
            let at = r.floor_char_boundary(LONG);
            let at = r[..at].rfind(' ').filter(|a| *a > LONG / 2).unwrap_or(at);
            out.push_str(&r[..at]);
            out.push('\n');
            r = r[at..].trim_start();
        }
        out.push_str(r);
        out.push('\n');
    }
    out.truncate(out.trim_end().len());
    out
}

fn pdf(cfg: &Config, p: &Path, stop: &dyn Fn() -> bool) -> Result<Doc, String> {
    let from = crate::os::pdf_words(&cfg.llm_root);
    let last = PAGES.to_string();
    let args = ["-enc", "UTF-8", "-eol", "unix", "-layout", "-l", &last].map(std::ffi::OsStr::new);
    // (without it the pages are looked at as pictures)
    let (out, end, sure) = if from.is_file() {
        let r = closed::program(cfg, from.parent().unwrap_or(&from), crate::os::PDF_WORDS).and_then(|exe| {
            let copy = closed::Copy::of(cfg, p)?;
            run_closed(&exe, &[&args[..], &[copy.0.as_os_str(), std::ffi::OsStr::new("-")]].concat(), Limits { secs: 90, memory_mb: 1_000, out_mb: MOST >> 20 }, stop)
        });
        match r {
            Ok(r) if r.end == End::Stopped => return Err("it was stopped".into()),
            Ok(r) => (String::from_utf8_lossy(&r.out).into_owned(), r.end, r.end != End::Done || r.code == Some(0) || !r.out.is_empty()),
            Err(_) => (String::new(), End::Done, false),
        }
    } else {
        (String::new(), End::Done, false)
    };
    // a page ends with a form feed; the last one may have been broken off
    let mut l: Vec<String> = out.split('\u{c}').map(|t| layout::page(t.trim_matches('\n').trim_end())).collect();
    l.pop();
    let drawn = apart::pages(p, stop);
    let total = drawn.clone().unwrap_or(0).max(l.len());
    if total == 0 {
        return Err("it is locked with a password, or damaged".into());
    }
    let mut notes = vec![];
    // (what it had no words for is drawn when somebody wants to see it; what it did not reach is not said to be empty)
    if end == End::Done {
        l.resize(total.min(PAGES), String::new());
    }
    if l.len() < total || end != End::Done {
        notes.push(format!("Only its first {} can be read here{}.", count(l.len(), "page"), if end == End::Done { "" } else { ": it takes too much time or room" }));
    }
    if l.iter().any(|t| t.contains(|c: char| c.is_ascii_digit())) {
        notes.push("Small raised digits, such as the mark of a note, stand here like all others, beside or joined to the number before them.".into());
    }
    let todo = l.iter().enumerate().filter(|(_, t)| letters(t) < FEW).map(|x| x.0).collect();
    Ok(Doc { kind: "PDF".into(), unit: "page".into(), pages: l.into_iter().enumerate().map(|(i, t)| (format!("page {}", i + 1), t)).collect(), total, todo, looked: vec![], notes, unsure: !sure, failed: vec![] })
}

/// are there words in what was read from the picture of a page that the page itself does not have
fn says_more(read: &str, own: &str) -> bool {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 1).map(String::from).collect::<std::collections::HashSet<_>>();
    words(read).difference(&words(own)).count() >= 3
}
fn letters(t: &str) -> usize {
    t.chars().filter(|c| c.is_alphanumeric()).count()
}

/// looks at pages that are pictures, as long as there is time
struct Eyes<'a> {
    cfg: &'a Config,
    p: &'a Path,
    until: Instant,
    stop: &'a dyn Fn() -> bool,
    changed: bool,
}
impl Eyes<'_> {
    /// page `i` has its words now, or what stands there says why not; false: no time is left
    fn see(&mut self, d: &mut Doc, i: usize) -> bool {
        if !d.todo.contains(&i) {
            return true;
        }
        if Instant::now() > self.until || (self.stop)() {
            return false;
        }
        let own = letters(&d.pages[i].1);
        let r = apart::page_words(self.p, i, if own < NONE { 0 } else { own }, self.stop);
        if (self.stop)() {
            return false;
        }
        d.todo.retain(|x| *x != i);
        self.changed |= r.is_ok();
        match r {
            // (its own words are exact, so they stay; what was read from the picture comes after them)
            Ok(Some(t)) if own >= NONE => if says_more(&t, &d.pages[i].1) {
                d.pages[i].1 = format!("{}\n(Most of this page is a picture. Its words, read by a program:)\n{}", d.pages[i].1, t);
            },
            Ok(Some(t)) => {
                if t.len() > d.pages[i].1.len() {
                    d.pages[i].1 = t;
                }
                d.looked.push(i);
            }
            Ok(None) => {}
            Err(e) => {
                d.failed.push((i, d.pages[i].1.clone()));
                d.pages[i].1 = format!("{}(This page could not be drawn, so what else is on it is not known: {}.)", if d.pages[i].1.is_empty() { String::new() } else { format!("{}\n", d.pages[i].1) }, e);
            }
        }
        true
    }
}

// ------------------------------------------------------------------------------------------------ the answer

fn open(ask: &Value, h: &Here) -> Result<Answer, String> {
    let Found { path, name, held: _held } = (h.file)(&given(ask, "file"))?;
    let no = |e: String| format!("{} could not be opened: {}.", name, e);
    let mut d = match said::RECORDINGS.contains(&ending(&path).as_str()).then(|| apart::plays(&path, h.stop)).flatten() {
        Some((film, true, _)) => recording(&said::of(h, &path, None).map_err(no)?, film && h.sees()),
        Some((..)) => return Err(format!("{} has no sound. look_closer shows the picture at a moment of it.", name)),
        None => prepared(h.cfg, &path, false, h.stop).map_err(no)?,
    };
    let mut eyes = Eyes { cfg: h.cfg, p: &path, until: Instant::now() + LOOK, stop: h.stop, changed: false };
    let t = told(&name, &mut d, &given(ask, "part"), &given(ask, "find"), h.room, &mut |d, i| eyes.see(d, i));
    if eyes.changed {
        keep(kept(h.cfg, &path, "pages").as_deref(), &d.to_keep());
        super::find::forget(&path);
    }
    let mut t = t?;
    if d.kind.starts_with("picture") && h.sees() {
        t.push_str("\nTo see the picture itself, use look_closer.");
    }
    Ok(t.into())
}
fn count(n: usize, one: &str) -> String {
    format!("{} {}{}", group(n as u64), one, if n == 1 { "" } else { "s" })
}

type See<'a> = &'a mut dyn FnMut(&mut Doc, usize) -> bool;
fn told(name: &str, d: &mut Doc, part: &str, find: &str, room: usize, see: See) -> Result<String, String> {
    let (from, to, line) = wanted(name, d, part)?;
    let mut o = format!("{}: {}", name, d.kind);
    let sheets = d.unit == "sheet";
    if sheets {
        let l: Vec<String> = d.pages.iter().take(40).map(|(n, t)| format!("{} ({})", n.trim_start_matches("sheet "), count(t.lines().count(), "row"))).collect();
        o.push_str(&format!(", {}: {}{}", count(d.pages.len(), "sheet"), l.join(", "), if d.pages.len() > 40 { " and more" } else { "" }));
    } else if !d.unit.is_empty() {
        o.push_str(&format!(", {}", count(d.total.max(d.pages.iter().filter(|p| p.0 != "notes").count()), &d.unit)));
    }
    o.push_str(".\n");
    for n in d.notes.iter().take(10) {
        o.push_str(&format!("{}\n", n));
    }
    if d.notes.len() > 10 {
        o.push_str(&format!("... and {} more notes on this file.\n", d.notes.len() - 10));
    }
    if !find.is_empty() {
        return Ok(found(o, d, find, (from, to), room, see));
    }
    let end = to.unwrap_or(d.pages.len());
    let start = o.len();
    let mut next = None;
    for i in from..end {
        if !see(d, i) {
            next = Some((i, 0));
            o.push_str("There was no time to look at more pages: the next one is a picture.\n");
            break;
        }
        let first = if i == from { line } else { 0 };
        let how = if d.looked.contains(&i) { " (a picture; its words were read by a program)" } else { "" };
        let head = if d.pages[i].0.is_empty() { String::new() } else { format!("--- {}{}\n", d.pages[i].0, how) };
        let left = room.saturating_sub(o.chars().count() + head.len());
        let (t, more) = lines(&d.pages[i].1, first, left, sheets);
        // whole pages; only one that fits no answer at all is given in parts
        if (more.is_some() || t.chars().count() > left) && o.len() > start {
            next = Some((i, 0));
            break;
        }
        o.push_str(&head);
        o.push_str(if t.is_empty() { "(no words on it)\n" } else { &t });
        if let Some(l) = more {
            next = Some((i, l));
            break;
        }
    }
    if let Some((i, l)) = next {
        let n = d.pages[i].0.as_str();
        let l = if l == 0 { String::new() } else { format!("{} {}", if sheets { "row" } else { "line" }, l + 1) };
        let at = match to {
            None => ["from", n, &l].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" "),
            Some(t) => format!("{}{}{}", n, if t > i + 1 && !sheets { format!("-{}", t) } else { String::new() }, if l.is_empty() { l } else { format!(" from {}", l) }),
        };
        o.push_str(&format!("There is more. To read on: part \"{}\"", at));
    }
    Ok(o)
}
/// lines of a page from number `from` on, as many as fit, and the number of the next one. In a sheet each has its number in front
fn lines(t: &str, from: usize, room: usize, sheet: bool) -> (String, Option<usize>) {
    let (mut o, mut n, mut empty) = (String::new(), 0, 0);
    for (i, l) in t.lines().enumerate().skip(from) {
        if sheet && l.is_empty() {
            empty += 1;
            continue;
        }
        let mut s = String::new();
        if empty > 0 {
            s = format!("({} empty)\n", if empty == 1 { format!("row {} is", i) } else { format!("rows {} to {} are", i + 1 - empty, i) });
            empty = 0;
        }
        if sheet {
            s.push_str(&format!("{}: ", i + 1));
        }
        s.push_str(&short(l));
        s.push('\n');
        let k = s.chars().count();
        if n + k > room && n > 0 {
            return (o, Some(i));
        }
        n += k;
        o.push_str(&s);
    }
    (o, None)
}
fn short(l: &str) -> String {
    let k = l.chars().count();
    if k <= LINE { l.to_string() } else { format!("{}... (this line goes on: it has {} letters)", l.chars().take(LINE).collect::<String>(), group(k as u64)) }
}

/// which pages: the first, the one behind the last (None: as many as fit), and the line to begin at
fn wanted(name: &str, d: &Doc, part: &str) -> Result<(usize, Option<usize>, usize), String> {
    let mut p = part.trim().trim_matches(['"', '\'', '.']).trim().to_string();
    let is = |l: &str, p: &str| l.eq_ignore_ascii_case(p) || l.split_once(' ').is_some_and(|x| x.1.eq_ignore_ascii_case(p)) || l.to_lowercase() == p.to_lowercase();
    let at = |p: &str| -> Option<usize> { d.pages.iter().position(|x| !p.is_empty() && is(&x.0, p)) };
    let (mut line, mut on) = (0, false);
    // ("from page 3 line 121", "sheet Prices from row 120", "line 120"; a sheet may be called like that)
    if at(&p).is_none() {
        if p.get(..5).is_some_and(|x| x.eq_ignore_ascii_case("from ")) {
            p = p[5..].trim().to_string();
            on = true;
        }
        let low = p.to_lowercase();
        for w in ["from line ", "from row ", "line ", "row "] {
            if low.len() != p.len() {
                break;
            }
            if let Some((i, n)) = low.rfind(w).filter(|i| *i == 0 || low[..*i].ends_with(' ')).and_then(|i| Some((i, low[i + w.len()..].trim().replace(',', "").parse::<usize>().ok()?))) {
                line = n.saturating_sub(1);
                p = p[..i].trim().trim_end_matches(',').to_string();
                break;
            }
        }
    }
    let whole = |i: usize| (i, if on { None } else { Some(i + 1) }, line);
    let r = if p.is_empty() || p.eq_ignore_ascii_case("all") {
        Some((0, None, line))
    } else if let Some(i) = at(&p) {
        Some(whole(i))
    } else {
        // "3-5", "pages 3 to 5", "p. 7", "slide no. 2"
        let q: String = p.to_lowercase().replace(" to ", "-").replace(['\u{2013}', '\u{2014}'], "-").chars().filter(|c| *c != ',').map(|c| if c.is_ascii_digit() || c == '-' { c } else { ' ' }).collect();
        // (two numbers with a word between them that is not known here, "3 und 5", are not 35)
        let q = q.split_whitespace().collect::<Vec<_>>().join(" ").replace(" -", "-").replace("- ", "-");
        let n: Vec<usize> = q.split('-').filter_map(|n| n.parse().ok()).collect();
        let words = p.chars().filter(|c| c.is_alphabetic()).count();
        let nth = |n: usize| at(&n.to_string()).or_else(|| (d.unit == "sheet" || d.unit.is_empty()).then(|| n.wrapping_sub(1)).filter(|i| *i < d.pages.len()));
        match n[..] {
            _ if words > 14 || q.contains(' ') => None,
            [a] => nth(a).map(whole),
            [a, b] if a <= b => nth(a).map(|i| (i, Some(nth(b).unwrap_or(d.pages.len() - 1) + 1), line)),
            _ => None,
        }
    };
    let (a, b, line) = r.ok_or_else(|| {
        let l: Vec<&str> = d.pages.iter().take(30).map(|x| x.0.trim_start_matches("sheet ")).collect();
        let there = match d.unit.as_str() {
            "" => "It has no pages. Leave part out, or give a line (\"line 120\").".to_string(),
            "sheet" => format!("Its sheets are: {}{}.", l.join(", "), if d.pages.len() > l.len() { format!(" and {} more", d.pages.len() - l.len()) } else { String::new() }),
            u if d.total > d.pages.len() => format!("It has {}, and the first {} can be read here.", count(d.total, u), group(d.pages.len() as u64)),
            u => format!("It has {}.", count(d.pages.iter().filter(|p| p.0 != "notes").count(), u)),
        };
        format!("There is no part \"{}\" in {}. {}", part.chars().take(60).collect::<String>(), name, there)
    })?;
    let has = d.pages.get(a).map(|p| p.1.lines().count()).unwrap_or(0);
    if line > 0 && line >= has {
        return Err(format!("There is no line {} there: it has {}.", line + 1, count(has, "line")));
    }
    Ok((a, b, line))
}

/// a letter for comparing: small, without the ways a document has of writing the same
fn flat(t: &str) -> String {
    let mut o = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '\u{fb00}' => o.push_str("ff"),
            '\u{fb01}' => o.push_str("fi"),
            '\u{fb02}' => o.push_str("fl"),
            '\u{fb03}' => o.push_str("ffi"),
            '\u{fb04}' => o.push_str("ffl"),
            '\u{ad}' | '\u{200b}' => {}
            '\u{2018}' | '\u{2019}' => o.push('\''),
            '\u{201c}' | '\u{201d}' | '\u{201e}' => o.push('"'),
            '\u{2010}'..='\u{2014}' => o.push('-'),
            c if c.is_whitespace() => if !o.ends_with(' ') { o.push(' ') },
            c => o.extend(c.to_lowercase()),
        }
    }
    o
}
/// the numbers of the lines on which a phrase begins, also when it goes on in the next line
fn phrase(t: &str, w: &str) -> Vec<usize> {
    // (a word that is cut in two at the end of a line is one word: "Rechnungs-" and "betrag". Or it has that hyphen of its own: "well-" and "known")
    let rows: Vec<&str> = t.lines().collect();
    let cut = |i: usize| {
        let l = rows[i].trim_end();
        let head = l.strip_suffix(['-', '\u{2010}', '\u{ad}']).is_some_and(|h| h.ends_with(char::is_alphabetic));
        head && rows.get(i + 1).is_some_and(|n| n.trim_start().starts_with(char::is_lowercase))
    };
    let cuts: Vec<bool> = (0..rows.len()).map(cut).collect();
    let mut l = vec![];
    for own in [false, true] {
        if own && !cuts.contains(&true) {
            break;
        }
        let (mut all, mut at) = (String::new(), vec![]);
        for (r, cut) in rows.iter().zip(&cuts) {
            at.push(all.len());
            let r = flat(r);
            match cut {
                true if !own => all.push_str(r.trim().trim_end_matches('-')),
                true => all.push_str(r.trim()),
                false => {
                    all.push_str(r.trim());
                    all.push(' ');
                }
            }
        }
        l.extend(all.match_indices(w).map(|(i, _)| at.partition_point(|a| *a <= i) - 1));
    }
    l.sort_unstable();
    l.dedup();
    l
}
fn found(mut o: String, d: &mut Doc, find: &str, (from, to): (usize, Option<usize>), room: usize, see: See) -> String {
    let end = to.unwrap_or(d.pages.len());
    let w = flat(find.trim_matches(['"', ' ']));
    if w.is_empty() {
        o.push_str("find holds no word to look for.\n");
        return o;
    }
    let mut late = None;
    for i in from..end {
        if !see(d, i) {
            late = Some(i);
            break;
        }
    }
    let end = late.unwrap_or(end);
    // the words as they stand; else pages that have all of them
    let mut hits: Vec<(usize, Vec<usize>)> = (from..end).map(|i| (i, phrase(&d.pages[i].1, &w))).filter(|h| !h.1.is_empty()).collect();
    let single: Vec<&str> = w.split(' ').filter(|x| !x.is_empty()).collect();
    let mut together = true;
    if hits.is_empty() && single.len() > 1 {
        together = false;
        for i in from..end {
            let l: Vec<Vec<usize>> = single.iter().map(|x| phrase(&d.pages[i].1, x)).collect();
            if l.iter().all(|x| !x.is_empty()) {
                // the lines with most of the words
                let mut n = std::collections::BTreeMap::new();
                l.iter().flatten().for_each(|k| *n.entry(*k).or_insert(0) += 1);
                let most = n.values().copied().max().unwrap_or(0);
                hits.push((i, n.into_iter().filter(|x| x.1 == most).map(|x| x.0).take(5).collect()));
            }
        }
    }
    let q: String = find.chars().take(100).collect();
    let places: usize = hits.iter().map(|h| h.1.len()).sum();
    if hits.is_empty() {
        o.push_str(&format!("\"{}\" is not in it.", q));
        let l: Vec<String> = single.iter().filter(|_| single.len() > 1).filter_map(|x| (from..end).find(|i| !phrase(&d.pages[*i].1, x).is_empty()).map(|i| format!("\"{}\"{}", x, if d.pages[i].0.is_empty() { String::new() } else { format!(" ({})", d.pages[i].0) }))).collect();
        o.push_str(&if l.is_empty() { " Try other words, or fewer.\n".into() } else { format!(" Of its words there are: {}.\n", l.join(", ")) });
        let no: Vec<&str> = d.failed.iter().filter(|f| (from..end).contains(&f.0)).take(20).map(|f| d.pages[f.0].0.as_str()).collect();
        if !no.is_empty() {
            o.push_str(&format!("But it may stand where nothing could be read this time: {}.\n", no.join(", ")));
        }
    } else {
        o.push_str(&if together { format!("\"{}\" stands in {}", q, count(places, "place")) } else { format!("\"{}\" does not stand there like that. Its words are together", q) });
        if !d.unit.is_empty() {
            let l: Vec<&str> = hits.iter().take(60).map(|h| d.pages[h.0].0.trim_start_matches("sheet ").trim_start_matches(&format!("{} ", d.unit))).collect();
            o.push_str(&format!(" on {}: {}{}", count(hits.len(), &d.unit), l.join(", "), if hits.len() > 60 { " and more" } else { "" }));
        }
        o.push_str(".\n");
    }
    let sheet = d.unit == "sheet";
    let around = if sheet { 0 } else { 2 };
    'all: for (n, (i, l)) in hits.iter().enumerate() {
        let (name, t) = &d.pages[*i];
        let all: Vec<&str> = t.lines().collect();
        let mut done = 0;
        for (k, at) in l.iter().enumerate() {
            let (a, b) = (at.saturating_sub(around).max(done), (at + around + 1).min(all.len()));
            let mut s = if a > done || k == 0 { format!("--- {}{}line {}{}\n", name, if name.is_empty() { "" } else { ", " }, at + 1, if d.looked.contains(i) { " (read from a picture by a program)" } else { "" }) } else { String::new() };
            // (a row of a sheet says little without the names of its columns)
            if sheet && k == 0 && *at > 0 && all.first().is_some_and(|l| !l.is_empty()) {
                s.push_str(&format!("1: {}\n", short(all[0])));
            }
            for (j, x) in all.iter().enumerate().take(b).skip(a) {
                s.push_str(&if sheet { format!("{}: {}\n", j + 1, short(x)) } else { format!("{}\n", short(x)) });
            }
            if o.chars().count() + s.chars().count() > room && (n, k) != (0, 0) {
                let left: usize = hits[n..].iter().map(|h| h.1.len()).sum::<usize>() - k;
                o.push_str(&format!("... and {}. To see them, add part (\"{}\") or more words.\n", count(left, "more place").replace("places", "places"), if d.unit.is_empty() { format!("line {}", a + 1) } else { name.clone() }));
                break 'all;
            }
            o.push_str(&s);
            done = b;
        }
    }
    if let Some(i) = late {
        o.push_str(&format!("The pages from {} on are pictures nobody has looked at yet, and the time was up. To go on: the same find with part \"{}-{}\"\n", d.pages[i].0, d.pages[i].0, d.pages.len()));
    }
    o
}

/// made-up documents for the tests of the toolbox
#[cfg(test)]
pub mod sample {
    use super::*;
    /// a PDF of these objects; the first is its beginning
    pub fn pdf_of(objs: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = vec![];
        for (i, o) in objs.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n", i + 1).bytes());
            out.extend(o);
            out.extend(b"\nendobj\n");
        }
        let x = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
        at.iter().for_each(|a| out.extend(format!("{:010} 00000 n \n", a).bytes()));
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", objs.len() + 1, x).bytes());
        out
    }
    pub fn stream(head: &str, b: &[u8]) -> Vec<u8> {
        [format!("<< {} /Length {} >>\nstream\n", head, b.len()).as_bytes(), b, b"\nendstream"].concat()
    }
    /// a page each: its lines of text, or a picture (a JPEG with its size) that fills it
    pub enum Page<'a> {
        Text(&'a [&'a str]),
        Picture(&'a [u8], u32, u32),
    }
    pub fn pdf(pages: &[Page]) -> Vec<u8> {
        let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + i * 3)).collect();
        let mut o = vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(), format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).into_bytes(), b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec()];
        for (i, p) in pages.iter().enumerate() {
            let n = 4 + i * 3;
            o.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> /XObject << /P {} 0 R >> >> >>", n + 1, n + 2).into_bytes());
            match p {
                Page::Text(l) => {
                    let s: String = l.iter().enumerate().map(|(i, t)| format!("BT /F1 14 Tf 72 {} Td ({}) Tj ET\n", 720 - i * 20, t)).collect();
                    o.push(stream("", s.as_bytes()));
                    o.push(b"null".to_vec());
                }
                Page::Picture(b, w, h) => {
                    o.push(stream("", format!("q 612 0 0 {} 0 200 cm /P Do Q", 612 * h / w).as_bytes()));
                    o.push(stream(&format!("/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode", w, h), b));
                }
            }
        }
        pdf_of(&o)
    }
    /// a white picture with these words in it, in big letters, as PNG and as JPEG
    pub fn words_in(to: &Path, words: &str, w: u32, h: u32) -> Vec<u8> {
        crate::os::draw(to, words, w, h);
        let (p, ..) = crate::media::picture(to, 4000).unwrap();
        let j = to.with_extension("jpg");
        crate::media::save_jpeg(&p, &j).unwrap();
        std::fs::read(j).unwrap()
    }
    pub fn cfg(d: &Path) -> Config {
        let (state, kept) = (d.join("state").to_string_lossy().into_owned(), d.join("ws").join("kept").to_string_lossy().into_owned());
        Config::load(&|k| match k {
            "QD_STATE" => Some(state.clone()),
            "QD_LOCAL_ONLY_ROOTS" => Some(kept.clone()),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::sample::{Page, cfg, pdf, pdf_of, words_in};
    use super::*;
    use serde_json::json;

    /// the words of a document are kept nowhere when it stays on this PC, also where a role reads its own copy of the project
    #[test]
    fn a_copy_of_a_private_document_leaves_no_words() {
        let (d, ws, mut c) = place("copied");
        c.local_only_roots = vec![ws.join("kept")];
        let copy = c.state_dir.join("worktrees").join("p1").join("sub-1");
        for f in ["kept/a.txt", "open/a.txt"] {
            for top in [&ws, &copy] {
                let p = top.join(crate::os::native(f));
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, "words").unwrap();
            }
        }
        let has = |top: &Path, f: &str| kept(&c, &top.join(crate::os::native(f)), "pages").is_some();
        // (what a copy is of cannot be told: nowhere)
        assert!(has(&ws, "open/a.txt") && !has(&ws, "kept/a.txt") && !has(&copy, "open/a.txt"));
        std::fs::write(copy.join(".git"), format!("gitdir: {}/.git/worktrees/sub-1\n", ws.to_string_lossy().replace('\\', "/"))).unwrap();
        assert!(has(&copy, "open/a.txt") && !has(&copy, "kept/a.txt"));
        let _ = std::fs::remove_dir_all(d);
    }
    fn ask(c: &Config, ws: &Path, q: Value) -> Result<String, String> {
        super::super::in_folder(c, ws, |h| (TOOL.run)(&q, h).map(|a| a.text))
    }
    fn place(n: &str) -> (PathBuf, PathBuf, Config) {
        let d = crate::toolbox::test_dir(n);
        let ws = d.join("ws");
        std::fs::create_dir_all(ws.join("kept")).unwrap();
        let c = cfg(&d);
        (d, ws, c)
    }
    fn doc(unit: &str, pages: &[(&str, &str)]) -> Doc {
        Doc { kind: "Paper".into(), unit: unit.into(), pages: pages.iter().map(|p| (p.0.to_string(), p.1.to_string())).collect(), ..Doc::default() }
    }
    fn say(d: &Doc, part: &str, find: &str, room: usize) -> Result<String, String> {
        told("x", &mut d.clone(), part, find, room, &mut |_, _| true)
    }

    /// a word that is cut at the end of a line is found, on the line where it begins
    #[test]
    fn a_word_over_two_lines_is_found() {
        let t = "Der Rechnungs-\n  betrag ist hoch,\na well-\nknown sum. 1990-\n2000 and Nord-\nSee";
        for (w, at) in [("rechnungsbetrag ist", vec![0]), ("well-known", vec![2]), ("betrag ist hoch, a", vec![1]), ("1990- 2000", vec![3]), ("nord- see", vec![4]), ("hoch", vec![1]), ("nordsee", vec![])] {
            assert_eq!(phrase(t, w), at, "{}", w);
        }
    }
    /// what went wrong once is not kept as if the document were like that
    #[test]
    fn a_page_that_failed_is_tried_again() {
        let mut d = doc("page", &[("page 1", "one"), ("page 2", ""), ("page 3", "x")]);
        d.todo = vec![2];
        d.failed = vec![(1, String::new())];
        d.pages[1].1 = "(This page could not be drawn)".into();
        let k = d.to_keep();
        assert!(k.pages[1].1.is_empty() && k.todo == [1, 2] && k.failed.is_empty() && k.pages[0].1 == "one");
        let a = say(&d, "", "nowhere", 4000).unwrap();
        assert!(a.contains("is not in it") && a.contains("could be read this time: page 2."), "{}", a);
        // (one from before this was looked at is sure of its words)
        assert!(!serde_json::from_str::<Doc>(r#"{"kind":"PDF","unit":"page","pages":[],"total":1,"todo":[],"looked":[],"notes":[]}"#).unwrap().unsure);
    }

    #[test]
    fn whole_pages_and_how_to_read_on() {
        let long = "word ".repeat(100);
        let d = doc("page", &[("page 1", &long), ("page 2", &long), ("page 3", "end"), ("notes", "Note 1: n")]);
        let a = say(&d, "", "", 700).unwrap();
        assert!(a.starts_with("x: Paper, 3 pages.\n--- page 1\n") && !a.contains("--- page 2") && a.ends_with("part \"from page 2\""), "{}", a);
        assert!(say(&d, "page 2", "", 4000).unwrap().ends_with("word \n"));
        let a = say(&d, "from page 2", "", 4000).unwrap();
        assert!(!a.contains("--- page 1") && a.contains("--- page 2") && a.contains("--- page 3\nend\n--- notes") && !a.contains("There is more"), "{}", a);
        for p in ["2-3", "pages 2 to 3", "2\u{2013}3", "2 - 3"] {
            assert!(say(&d, p, "", 4000).is_ok_and(|a| a.contains("page 2") && a.contains("page 3") && !a.contains("notes")), "{}", p);
        }
        assert!(say(&d, "2-3", "", 535).unwrap().ends_with("part \"page 3\"") && say(&d, "1-3", "", 700).unwrap().ends_with("part \"page 2-3\""));
        assert!(say(&d, "p. 3", "", 700).unwrap().contains("--- page 3\nend"));
        assert!(say(&d, "1 und 3", "", 700).unwrap_err().contains("no part \"1 und 3\""));
        assert_eq!(say(&d, "9", "", 700).unwrap_err(), "There is no part \"9\" in x. It has 3 pages.");
        // one page that fits no answer is given by its lines
        let many: String = (1..=100).map(|i| format!("line number {}\n", i)).collect();
        let d = doc("", &[("", &many)]);
        let (mut all, mut part) = (String::new(), String::new());
        for _ in 0..20 {
            let a = say(&d, &part, "", 400).unwrap();
            let (t, on) = a.split_once("There is more. To read on: part \"").map(|x| (x.0.to_string(), x.1.trim_end_matches('"').to_string())).unwrap_or((a, String::new()));
            all.push_str(t.strip_prefix("x: Paper.\n").unwrap());
            part = on;
            if part.is_empty() {
                break;
            }
        }
        assert_eq!(all, many);
        assert!(say(&d, "line 101", "", 400).is_err() && say(&d, "line 100", "", 400).unwrap().ends_with("line number 100\n"));
    }
    #[test]
    fn sheets_have_their_names_and_rows_their_numbers() {
        let d = doc("sheet", &[("sheet Prices", "Item\tPrice\n\n\nPen\t3"), ("sheet 2024", "a"), ("sheet Old one", "b")]);
        let a = say(&d, "", "", 4000).unwrap();
        assert!(a.starts_with("x: Paper, 3 sheets: Prices (4 rows), 2024 (1 row), Old one (1 row).\n--- sheet Prices\n1: Item\tPrice\n(rows 2 to 3 are empty)\n4: Pen\t3\n--- sheet 2024\n"), "{}", a);
        for (p, has) in [("prices", "Pen"), ("sheet Prices", "Pen"), ("2024", "1: a"), ("Old one", "1: b"), ("1", "Pen"), ("sheet 3", "1: b"), ("Prices from row 4", "4: Pen")] {
            assert!(say(&d, p, "", 4000).is_ok_and(|a| a.contains(has) && a.matches("---").count() == 1), "{}", p);
        }
        assert!(say(&d, "Prices", "", 100).unwrap().ends_with("1: Item\tPrice\nThere is more. To read on: part \"sheet Prices from row 4\""));
        assert!(say(&d, "", "", 100).unwrap().ends_with("part \"from sheet Prices row 4\""));
        assert!(say(&d, "from sheet Prices row 4", "", 4000).unwrap().contains("--- sheet Prices\n4: Pen\t3\n--- sheet 2024\n1: a\n"));
        assert!(say(&d, "Costs", "", 4000).unwrap_err().ends_with("Its sheets are: Prices, 2024, Old one."));
        assert!(say(&d, "", "pen", 4000).unwrap().ends_with("\"pen\" stands in 1 place on 1 sheet: Prices.\n--- sheet Prices, line 4\n1: Item\tPrice\n4: Pen\t3\n"));
    }
    #[test]
    fn only_the_places_of_the_words() {
        let d = doc("page", &[("page 1", "a\nb\nThe Late\nfee is 5%\nc\nd"), ("page 2", "nothing"), ("page 3", "a \u{fb01}ne \u{201c}late   fee\u{201d}")]);
        let a = say(&d, "", "late fee", 4000).unwrap();
        assert!(a.contains("\"late fee\" stands in 2 places on 2 pages: 1, 3.\n--- page 1, line 3\na\nb\nThe Late\nfee is 5%\nc\n--- page 3, line 1\n"), "{}", a);
        assert!(say(&d, "", "FINE \"late", 4000).unwrap().contains("1 place") && say(&d, "2-3", "late fee", 4000).unwrap().contains("1 place on 1 page: 3"));
        assert!(say(&d, "", "fee late", 4000).unwrap().contains("does not stand there like that. Its words are together on 2 pages: 1, 3."));
        assert!(say(&d, "", "late penalty", 4000).unwrap().contains("is not in it. Of its words there are: \"late\" (page 1).") && say(&d, "", "zebra", 4000).unwrap().contains("Try other words"));
        // many places: as many as fit, and how many more there are
        let d = doc("page", &[("page 1", &"x\n\n\n\n\n\n".repeat(200)), ("page 2", "x")]);
        let a = say(&d, "", "x", 1000).unwrap();
        assert!(a.contains("201 places") && a.chars().count() < 1200 && a.contains(" more places. To see them, add part (\"page 1\")"), "{}", a);
    }
    #[test]
    fn a_pdf_with_words_pictures_and_nothing() {
        if !crate::os::reads_all() {
            return;
        }
        let (d, ws, c) = place("pdf");
        let j = words_in(&d.join("w.png"), "Invoice 4711 total", 1600, 700);
        std::fs::write(ws.join("scan.pdf"), pdf(&[Page::Text(&["First page ALPHA with enough words"]), Page::Picture(&j, 1600, 700), Page::Text(&[])])).unwrap();
        let a = ask(&c, &ws, json!({"file": "scan.pdf"})).unwrap();
        assert!(a.starts_with("scan.pdf: PDF, 3 pages.\n--- page 1\n") && a.contains("ALPHA") && a.contains("--- page 2 (a picture; its words were read by a program)\n") && a.contains("4711") && a.contains("--- page 3 (a picture; its words were read by a program)\n(no words on it)"), "{}", a);
        // kept: the second time nothing is read again (the file with the words says something else now)
        let k: Vec<PathBuf> = std::fs::read_dir(d.join("state").join("texts")).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(k.len(), 1);
        let t = std::fs::read_to_string(&k[0]).unwrap();
        assert!(t.contains("4711"));
        std::fs::write(&k[0], t.replace("ALPHA", "BETA")).unwrap();
        assert!(ask(&c, &ws, json!({"file": "scan.pdf", "find": "beta"})).unwrap().contains("on 1 page: 1"));
        assert!(text_of(&c, &ws.join("scan.pdf"), &|| false).unwrap().0[1].1.contains("4711"));
        // another content is another text; one that must stay on this PC is kept nowhere
        std::fs::write(ws.join("scan.pdf"), pdf(&[Page::Text(&["Now GAMMA stands on this only page"])])).unwrap();
        assert!(ask(&c, &ws, json!({"file": "scan.pdf"})).unwrap().contains("GAMMA"));
        std::fs::copy(ws.join("scan.pdf"), ws.join("kept").join("b.pdf")).unwrap();
        std::fs::write(ws.join("kept").join("b.pdf"), pdf(&[Page::Text(&["And DELTA stands on this only page"])])).unwrap();
        assert!(ask(&c, &ws, json!({"file": "kept/b.pdf"})).unwrap().contains("DELTA"));
        assert_eq!(std::fs::read_dir(d.join("state").join("texts")).unwrap().count(), 2);
        // locked, or no PDF at all behind its first letters
        std::fs::write(ws.join("bad.pdf"), "%PDF-1.4 and nothing else").unwrap();
        assert!(ask(&c, &ws, json!({"file": "bad.pdf"})).unwrap_err().contains("locked with a password, or damaged"));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn a_pdf_with_a_million_pages() {
        let (d, ws, c) = place("million");
        // the same hundred pages, a hundred times, and that a hundred times
        let kids = |n: usize| format!("{} 0 R ", n).repeat(100);
        let o: Vec<Vec<u8>> = ["<< /Type /Catalog /Pages 2 0 R >>".to_string(), format!("<< /Type /Pages /Kids [{}] /Count 1000000 >>", kids(3)), format!("<< /Type /Pages /Parent 2 0 R /Kids [{}] /Count 10000 >>", kids(4)), format!("<< /Type /Pages /Parent 3 0 R /Kids [{}] /Count 100 >>", kids(5)), "<< /Type /Page /Parent 4 0 R /MediaBox [0 0 612 792] >>".into()].into_iter().map(String::into_bytes).collect();
        std::fs::write(ws.join("m.pdf"), pdf_of(&o)).unwrap();
        let t0 = Instant::now();
        let a = ask(&c, &ws, json!({"file": "m.pdf", "part": "4"}));
        // (poppler, which counts them on Linux, does not believe such a tree)
        assert!(t0.elapsed().as_secs() < 100 && (cfg!(unix) && a.is_err()) || a.as_ref().is_ok_and(|a| a.contains("1,000,000 pages") && a.contains("Only its first 5,000 pages can be read here") && a.len() < 2_000), "{:?} {:?}", t0.elapsed(), a);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn hostile_texts_and_pictures() {
        let (d, ws, c) = place("hostile");
        // a line of 1 GB
        std::fs::write(ws.join("a.csv"), "id;".repeat(4_000)).unwrap();
        std::fs::File::options().write(true).open(ws.join("a.csv")).unwrap().set_len(1 << 30).unwrap();
        let t0 = Instant::now();
        let a = ask(&c, &ws, json!({"file": "a.csv"})).unwrap();
        assert!(a.contains("only the first 21.0 MB can be read here") && a.contains("(this line goes on") && a.len() < 6_000, "{}", &a[..a.len().min(500)]);
        // a picture that says it is 60,000 x 60,000 points
        let part = |k: &[u8], b: &[u8]| {
            let mut crc = flate2::Crc::new();
            crc.update(k);
            crc.update(b);
            [&(b.len() as u32).to_be_bytes()[..], k, b, &crc.sum().to_be_bytes()].concat()
        };
        let size = 60_000u32.to_be_bytes();
        std::fs::write(ws.join("big.png"), [&b"\x89PNG\r\n\x1a\n"[..], &part(b"IHDR", &[&size[..], &size, &[1, 0, 0, 0, 0]].concat()), &part(b"IDAT", &[0x78, 0x9c, 3, 0, 0, 0, 0, 1]), &part(b"IEND", b"")].concat()).unwrap();
        let e = ask(&c, &ws, json!({"file": "big.png"})).unwrap_err();
        assert!(e.contains("60000 x 60000 points") && e.contains("is not opened"), "{}", e);
        assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
        // text in the middle of a letter at the limit is still read as what it is
        std::fs::write(ws.join("b.txt"), format!("a{}", "\u{e9}".repeat(11 << 20))).unwrap();
        assert!(ask(&c, &ws, json!({"file": "b.txt"})).unwrap().contains("a\u{e9}\u{e9}"));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn what_was_kept_goes_after_a_while() {
        let (d, _, c) = place("sweep");
        let t = d.join("state").join("texts");
        std::fs::create_dir_all(&t).unwrap();
        for (n, days) in [("new", 1), ("old", 40)] {
            std::fs::write(t.join(n), "x").unwrap();
            std::fs::File::options().write(true).open(t.join(n)).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(days * 86_400)).unwrap();
        }
        sweep(&c);
        assert!(t.join("new").is_file() && !t.join("old").exists());
        let _ = std::fs::remove_dir_all(d);
    }
    /// a scan with a line of real text stamped on it, as courts and scanners do: the line alone would pass for the whole page
    #[test]
    fn a_stamped_scan_is_read_and_a_short_page_is_not_drawn_for_nothing() {
        if !crate::os::reads_all() {
            return;
        }
        let d = crate::toolbox::test_dir("stamped");
        let (c, ws) = (cfg(&d), d.join("ws"));
        std::fs::create_dir_all(&ws).unwrap();
        let jpg = words_in(&d.join("w.png"), "Pay 500 euro", 1200, 800);
        let mut b = pdf(&[Page::Picture(&jpg, 1200, 800), Page::Text(&["Thank you for your letter of last week"])]);
        let old = b"/P Do Q";
        let i = b.windows(old.len()).position(|w| w == old).unwrap();
        let from = b[..i].windows(8).rposition(|w| w == b"/Length ").unwrap() + 8;
        let to = from + b[from..].iter().position(|c| *c == b' ').unwrap();
        let n: usize = std::str::from_utf8(&b[from..to]).unwrap().parse().unwrap();
        let more = b" BT /F1 10 Tf 72 770 Td (Case 1:21-cv-00123 Document 45 Filed 03/01/21) Tj ET";
        b.splice(i + old.len()..i + old.len(), more.iter().copied());
        b.splice(from..to, (n + more.len()).to_string().bytes());
        std::fs::write(ws.join("a.pdf"), &b).unwrap();
        let t = ask(&c, &ws, json!({"file": "a.pdf"})).unwrap();
        assert!(t.contains("Case 1:21-cv-00123") && t.contains("(Most of this page is a picture. Its words, read by a program:)\n") && t.contains("\nPay 500 euro\n") && !t.contains("(a picture;"), "{}", t);
        assert!(t.trim_end().ends_with("--- page 2\nThank you for your letter of last week"), "{}", t);
        assert!(t.contains("Small raised digits"), "{}", t);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn a_quotation_mark_is_no_word_to_find() {
        let d = crate::toolbox::test_dir("quote");
        let (c, ws) = (cfg(&d), d.join("ws"));
        std::fs::create_dir_all(&ws).unwrap();
        let rels = "<R><Relationship Id=\"r1\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"r2\" Target=\"worksheets/sheet2.xml\"/></R>";
        crate::toolbox::zip::made(&ws.join("a.xlsx"), &[("xl/workbook.xml", "<w><sheet name=\"A\" r:id=\"r1\"/><sheet name=\"B\" r:id=\"r2\"/></w>"), ("xl/_rels/workbook.xml.rels", rels), ("xl/worksheets/sheet1.xml", "<w/>"), ("xl/worksheets/sheet2.xml", "<w><row><c><v>1</v></c></row></w>")], None);
        for n in ["\"", "\" \"", "'"] {
            let t = ask(&c, &ws, json!({"file": "a.xlsx", "find": n}));
            assert!(t.as_ref().is_ok_and(|t| t.contains("find holds no word") || t.contains("not in it") || t.contains("sheet A")), "{:?}: {:?}", n, t);
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
