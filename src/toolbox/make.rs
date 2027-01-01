// make_file: a real Word document, Excel table, set of slides or PDF from what a model writes as Markdown, or from a file of the folder.
//
// The model writes words, this makes the file: no model has to know how a .docx is built, and none gets a program to run for it. What is
// made is new each time: it goes through the owner's card like any file a model writes, never over a file that was not made here in this
// chat (way.rs). The files hold no macros, and nothing in them loads from the internet: links are there to be pressed, a formula that would
// fetch something is written as text (sums.rs), a picture is one of the folder that the model may read, drawn anew, so that where and with
// what a photo was taken does not go along. A PDF is printed by the browser that check_page uses, with the same walls around it.
mod chart;
mod docx;
mod md;
mod office;
mod pptx;
mod sums;
mod web;
mod xlsx;

use super::{Answer, Found, Here, Part, Tool, apart, code, ending, given, page};
use crate::media::WHOLE;
use crate::util::{group, off_pc};
use md::Block;
use serde_json::{Value, json};
use std::path::Path;

pub static TOOL: Tool = Tool {
    name: "make_file",
    label: "Make a file",
    about: "Make a real file for the user: a Word document, an Excel table, slides or a PDF. Write its words as Markdown. Excel: each table is a sheet named after the heading above it, its head is row 1, and a cell may be a formula: =SUM(C2:C9). Slides: each heading begins one. A chart: a ```chart block, its first line bar, line or pie and a title, then a table of its numbers. You are told what the formulas give and what was left out.",
    parts: &[
        Part { name: "name", kind: "string", about: "Its name: offer.docx, costs.xlsx, talk.pptx or report.pdf", must: true, only: &[] },
        Part { name: "text", kind: "string", about: "What is in it. A picture of the folder: ![its words](plan.png)", must: false, only: &[] },
        Part { name: "from", kind: "string", about: "Instead of text: the file it is made from (.md, .txt, .csv, or .html for a PDF)", must: false, only: &[] },
        Part { name: "wide", kind: "boolean", about: "Word and PDF: the pages lie on their side", must: false, only: &[] },
    ],
    writes: "a Word, Excel, PowerPoint or PDF file",
    fits,
    run: ask,
};
const KINDS: [&str; 4] = ["docx", "xlsx", "pptx", "pdf"];
/// the largest text it is made from, and how long a side of a picture in it is at most
const TEXT_MOST: u64 = 4_000_000;
const EDGE: u32 = 2_200;
/// the most cells of the tables in one file for reading (a sheet takes more: xlsx.rs), and the most pictures
const CELLS: usize = 200_000;
const PICTURES: usize = 300;
/// the largest text slides are made from, and the most slides
const TALK: usize = 400_000;
const SLIDES: usize = 500;
/// how many formulas are told with what they give
const SUMS: usize = 40;

/// where papers are at home: beside papers, tables, notes and pictures, or in a folder with nothing in it yet; in a folder of code only
/// where such files lie in it too
fn fits(h: &Here) -> bool {
    let has = |l: &[&str]| h.seen.iter().any(|f| l.contains(&ending(&f.path).as_str()));
    h.writes && !h.cwd.as_os_str().is_empty() && (h.seen.is_empty() || has(&["docx", "xlsx", "pptx", "pdf", "csv", "doc", "xls", "ppt", "odt", "ods"]) || (has(&["md", "txt", "png", "jpg", "jpeg"]) && !(code::TOOL.fits)(h)))
}
/// a text file of the folder, in whatever letters it is
fn plain(p: &Path) -> Result<String, String> {
    let e = |e: std::io::Error| format!("{} could not be read: {}", p.file_name().unwrap_or_default().to_string_lossy(), e);
    if std::fs::metadata(p).map_err(e)?.len() > TEXT_MOST {
        return Err(format!("That file is larger than {} MB, too much to make one file from.", TEXT_MOST / 1_000_000));
    }
    Ok(crate::attach::decode(&std::fs::read(p).map_err(e)?))
}
/// a picture for the file, drawn anew: nothing that lay in the old file beside the picture goes along
fn picture(h: &Here, beside: &Path, src: &str) -> Result<docx::Pic, String> {
    let src = urlencoding(src);
    if src.contains("://") || src.starts_with("data:") || off_pc(Path::new(&src)) {
        return Err("only pictures of the folder can be put in".into());
    }
    // (whether it is there is asked by h.file alone, which first makes sure that the place is on this PC: only to look at
    // \\server\a.png makes Windows call that computer and sign in to it)
    let near = beside.parent().map(|d| d.join(&src).to_string_lossy().into_owned());
    let f = near.and_then(|p| (h.file)(&p).ok()).map_or_else(|| (h.file)(&src), Ok)?;
    // (its size first: asked for more points than it has it would be made larger)
    let (_, w, high, _) = apart::picture(&f.path, WHOLE, 16, h.stop)?;
    let (p, ..) = apart::picture(&f.path, WHOLE, (w.max(high) as u32).clamp(1, EDGE), h.stop)?;
    let (kind, bytes) = crate::media::for_model(&p)?;
    Ok(docx::Pic { bytes, jpg: kind == "image/jpeg", wide: p.w, high: p.h })
}
/// "my%20plan.png" -> "my plan.png"
fn urlencoding(s: &str) -> String {
    let (b, mut o, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|x| u8::from_str_radix(x, 16).ok())) {
            (b'%', Some(c)) => {
                o.push(c);
                i += 3;
            }
            (c, _) => {
                o.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(o).unwrap_or_else(|_| s.into())
}
/// now, as these files write it: "2026-12-25T21:00:00Z"
fn iso() -> String {
    let s = crate::util::iso_for_file(crate::util::now_ms());
    format!("{}T{}Z", &s[..10], s[11..19].replace('-', ":"))
}
fn many(n: usize, one: &str) -> String {
    format!("{} {one}{}", group(n as u64), if n == 1 { "" } else { "s" })
}
/// "3 headings, 1 table, 2 pictures, about 420 words". `put`: how many of its pictures really are in it
fn told(l: &[Block], put: usize) -> String {
    let n = |f: fn(&Block) -> bool| l.iter().filter(|b| f(b)).count();
    let mut o: Vec<String> = [("heading", n(|b| matches!(b, Block::Head(..)))), ("table", n(|b| matches!(b, Block::Table(..)))), ("chart", n(|b| matches!(b, Block::Code(c, t) if chart::is(c) && chart::read(c, t).is_ok()))), ("picture", put)].iter().filter(|x| x.1 > 0).map(|(w, n)| many(*n, w)).collect();
    fn count(b: &Block) -> usize {
        let r = |r: &[md::Run]| md::words(r).split_whitespace().count();
        match b {
            Block::Head(_, x) | Block::Text(x) | Block::Item { runs: x, .. } => r(x),
            Block::Quote(q) => q.iter().map(count).sum(),
            Block::Table(_, t) => t.iter().flatten().map(|c| r(c)).sum(),
            Block::Code(_, t) => t.split_whitespace().count(),
            _ => 0,
        }
    }
    o.push(format!("about {}", many(l.iter().map(count).sum(), "word")));
    o.join(", ")
}

fn ask(ask: &Value, h: &Here) -> Result<Answer, String> {
    let (name, mut text, from) = (given(ask, "name"), given(ask, "text"), given(ask, "from"));
    let wide = ask["wide"] == json!(true) || given(ask, "wide").eq_ignore_ascii_case("true");
    let end = ending(Path::new(&name));
    if !KINDS.contains(&end.as_str()) {
        return Err("The name says what is made: it must end with .docx, .xlsx, .pptx or .pdf. Other files you write yourself.".into());
    }
    // (before anything is looked for beside it: a name with a place in it could be one on another computer)
    if !super::way::plain_name(&name) {
        return Err("That is not the plain name of a file: give it without a folder.".into());
    }
    if text.is_empty() == from.is_empty() {
        return Err(if text.is_empty() { "Say what is to be in it: its words as Markdown in text, or in from the file it is made from." } else { "Give either text or from, not both." }.into());
    }
    let src: Option<Found> = if from.is_empty() { None } else { Some((h.file)(&from)?) };
    let kind = src.as_ref().map(|f| ending(&f.path)).unwrap_or_default();
    let beside = src.as_ref().map_or_else(|| h.cwd.join(&name), |f| f.path.clone());
    let when = iso();
    let page_of = matches!(kind.as_str(), "html" | "htm");
    if page_of && end != "pdf" {
        return Err("An HTML page can be made into a PDF only. For another file give its words as Markdown in text.".into());
    }
    if let Some(f) = &src {
        if !page_of && !["md", "markdown", "txt", "csv", "tsv", "tab"].contains(&kind.as_str()) {
            return Err(format!("{} cannot be made into another file as it is. Open it, then give in text what is to be in the new one.", f.name));
        }
        text = plain(&f.path)?;
    }
    let sheet = matches!(kind.as_str(), "csv" | "tsv" | "tab");
    let blocks = if sheet || page_of { vec![] } else if kind == "txt" { md::blocks(&md::typed(&text)) } else { md::blocks(&text) };
    let mut left: Vec<String> = vec![];
    let mut out = Answer::default();
    let (mut n, put) = (0, std::cell::Cell::new(0));
    let mut pic = |s: &str| {
        n += 1;
        let p = if n > PICTURES { Err(format!("it is more than the {PICTURES} pictures one file gets")) } else { picture(h, &beside, s) };
        put.set(put.get() + usize::from(p.is_ok()));
        p
    };
    // what stands in a CSV file, for a Word page, slides or a PDF: one table
    let rows = |text: &str| -> Vec<Vec<(String, bool)>> { xlsx::csv(text) };
    let title = beside.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let blocks = if sheet && end != "xlsx" { vec![Block::Head(1, vec![md::Run { text: title.clone(), ..Default::default() }]), xlsx::as_block(&rows(&text))] } else { blocks };
    let cells = md::cells_of(&blocks);
    if end != "xlsx" && cells > CELLS {
        return Err(format!("Its tables have {} cells, more than anybody reads on pages ({}). Make an Excel table (.xlsx) of them, or put in the rows that matter.", group(cells as u64), group(CELLS as u64)));
    }
    let (bytes, what): (Vec<u8>, String) = match end.as_str() {
        "docx" => {
            let (a, b) = (11_906, 16_838);
            let p = docx::Page { wide: if wide { b } else { a }, high: if wide { a } else { b }, title: String::new(), when };
            let (b, l) = docx::make(&blocks, &p, &mut pic);
            left = l;
            (b, told(&blocks, put.get()))
        }
        "pptx" => {
            let much = |n: String| Err(format!("{n} are more than anybody shows. Slides need the few words that are said to them; the whole text is better a Word document."));
            if text.len() > TALK {
                return much(format!("{} KB of text", group(text.len() as u64 / 1_000)));
            }
            let (b, n, l) = pptx::make(&blocks, "", &when, &mut pic);
            if n == 0 {
                return Err("There is nothing in it to make a slide from.".into());
            }
            if n > SLIDES {
                return much(format!("{} slides", group(n as u64)));
            }
            left = l;
            (b, format!("{}, {}", many(n, "slide"), told(&blocks, put.get())))
        }
        "xlsx" => {
            let (l, words, more) = if sheet { (vec![xlsx::Table { name: title, al: vec![], rows: rows(&text), chart: None }], 0, vec![]) } else { xlsx::tables(&blocks) };
            let m = xlsx::make(l, "", &when, h.stop)?;
            left = m.left;
            left.extend(more);
            if words > 0 {
                left.push(format!("{} beside the tables: a sheet holds tables only", many(words, "text")));
            }
            let mut t = m.sheets.join("; ");
            if !m.sums.is_empty() {
                t += &format!("\nWhat the formulas give:\n{}", m.sums.iter().take(SUMS).cloned().collect::<Vec<_>>().join("\n"));
                if m.sums.len() > SUMS {
                    t += &format!("\n(and {} more)", many(m.sums.len() - SUMS, "formula"));
                }
            }
            (m.file, format!("{}: {t}", many(m.sheets.len(), "sheet")))
        }
        _ => {
            let paper = if wide { "A4 landscape" } else { "A4" };
            let p = if page_of {
                page::print(h, page::Print::File(&beside), wide)?
            } else {
                let (html, l) = web::make(&blocks, "", paper, &mut |s| pic(s).map(|p| format!("data:image/{};base64,{}", if p.jpg { "jpeg" } else { "png" }, crate::attach::base64(&p.bytes))));
                left = l;
                page::print(h, page::Print::Text(&html), wide)?
            };
            left.extend(p.left);
            out.pictures = p.pictures;
            (p.pdf, format!("{}{}", many(p.pages, "page"), if page_of { String::new() } else { format!(", {}", told(&blocks, put.get())) }))
        }
    };
    if (h.stop)() {
        return Err("It was stopped, so nothing was written.".into());
    }
    // (the owner's card shows the words it is made of, for nobody can read a file like this one on a card)
    let shown = src.as_ref().map_or_else(String::new, |f| format!("(made from {})\n\n", f.name)) + &text;
    let made = (h.save)(&beside, &name, &bytes, &shown)?;
    out.text = format!("{made} is made ({} KB): {what}.", group((bytes.len() as u64).div_ceil(1000)));
    if !left.is_empty() {
        out.text += &format!("\nNot as you wrote it:\n- {}", left.iter().take(20).cloned().collect::<Vec<_>>().join("\n- "));
        out.text += "\nIf that matters, make it again under the same name: a file made here in this chat may be made anew.";
    }
    if !out.pictures.is_empty() {
        out.text += "\nThe picture shows its first page.";
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::{as_model, docs, in_folder, test_dir, way};
    use super::*;
    fn at<R>(name: &str, files: &[(&str, &[u8])], f: impl FnOnce(&Here, &Path) -> R) -> R {
        let d = test_dir(name);
        let ws = d.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        for (n, b) in files {
            std::fs::write(ws.join(n), b).unwrap();
        }
        let cfg = docs::sample::cfg(&d);
        let r = in_folder(&cfg, &ws, |h| f(h, &ws));
        let _ = std::fs::remove_dir_all(&d);
        r
    }
    fn png() -> Vec<u8> {
        crate::media::png(&crate::media::Pix { w: 40, h: 20, rgba: [200, 40, 40, 255].repeat(800) }).unwrap()
    }
    fn make(h: &Here, v: Value) -> Result<String, String> {
        ask(&v, h).map(|a| a.text)
    }
    const TEXT: &str = "# Offer\n\nDear **Alex**, see <https://example.com/a?b=1&c=2>.\n\n- One\n  - Two\n\n1. First\n\n| Item | Price |\n|---|--:|\n| Oven | \u{20ac} 1,250.00 |\n| Sum | =SUM(B2:B2) |\n\n![Plan](my%20plan.png)\n\n![Not there](no.png)\n\n```\nx < y\n```\n";
    /// \\server\share\a.png: to ask whether it is there is enough for Windows to call that computer and sign in to it. Every way there is refused
    /// before anything looks, and in the same words whether it exists or not
    #[test]
    fn a_picture_or_a_name_leads_to_no_other_computer() {
        at("make-off", &[("a.png", &png())], |h, _| {
            for src in [r"\\127.0.0.1\none\a.png", "%5C%5C127.0.0.1%5Cnone%5Ca.png", "%2F%2F127.0.0.1/none/a.png", "//127.0.0.1/none/a.png", r"\\?\UNC\127.0.0.1\none\a.png", r"%5c%5c.%5Cpipe%5Cx", r"\??\UNC\127.0.0.1\none", "file:%2F%2F127.0.0.1/none/a.png", "data:image/png;base64,AAAA"] {
                let t0 = std::time::Instant::now();
                assert_eq!(picture(h, &h.cwd.join("x.docx"), src).err().as_deref(), Some("only pictures of the folder can be put in"), "{src}");
                assert!(t0.elapsed().as_millis() < 500, "{src}: {:?}", t0.elapsed());
            }
            for name in [r"\\127.0.0.1\none\a.docx", "//127.0.0.1/none/a.docx", r"..\a.docx", "in/a.docx", r"C:\a.docx", "a:b.docx", "con.docx"] {
                assert!(make(h, json!({"name": name, "text": "![x](a.png)"})).unwrap_err().contains("not the plain name of a file"), "{name}");
            }
            assert!(make(h, json!({"name": "a.docx", "text": "![x](a.png) and ![y](%61.png)"})).unwrap().contains("2 pictures"));
        });
    }
    /// it ends when it is told to, and what would be too much for a page is said to be so
    #[test]
    fn too_much_is_told_and_stop_ends_it() {
        at("make-much", &[("big.csv", "1;2;3;4;5\n".repeat(50_000).as_bytes()), ("sums.csv", "1;=SUM(A:A)\n".repeat(50_000).as_bytes())], |h, _| {
            assert!(make(h, json!({"name": "a.docx", "from": "big.csv"})).unwrap_err().contains("250,000 cells"));
            for t in ["# a\n".repeat(600), "a ".repeat(300_000)] {
                assert!(make(h, json!({"name": "a.pptx", "text": t})).unwrap_err().contains("more than anybody shows"));
            }
            let many = make(h, json!({"name": "a.xlsx", "text": "|a|\n|-|\n|1|\n\n".repeat(300)})).unwrap_err();
            assert!(many.contains("300 tables are more"), "{many}");
            let t0 = std::time::Instant::now();
            let t = make(h, json!({"name": "a.xlsx", "from": "sums.csv"})).unwrap();
            assert!(t.contains("sums!B2 = 49999") && t.contains("not worked out here") && t0.elapsed().as_secs() < 60, "{:?} {}", t0.elapsed(), &t[..300]);
            let e = ask(&json!({"name": "b.xlsx", "from": "sums.csv"}), &Here { stop: &|| true, ..h.clone() }).err();
            assert_eq!(e.as_deref(), Some("It was stopped."));
        });
    }
    /// what was made is read by the reader the other tools have: every word of it is there
    #[test]
    fn what_is_made_can_be_read_again() {
        at("make", &[("my plan.png", &png())], |h, ws| {
            for n in ["a.docx", "a.pptx"] {
                let t = make(h, json!({"name": n, "text": TEXT})).unwrap();
                assert!(t.contains(&format!("{n} is made")) && t.contains("1 heading, 1 table") && t.contains("the picture no.png ("), "{t}");
                let r = way::call("open_document", &json!({"file": n}), h).unwrap().text;
                for w in ["Offer", "Alex", "One", "Two", "First", "Oven", "1,250.00", "x < y", "[Picture: Not there]"] {
                    assert!(r.contains(w), "{n}: {w} in {r}");
                }
            }
            let t = make(h, json!({"name": "a.xlsx", "text": TEXT})).unwrap();
            assert!(t.contains("Offer!B3 = 1250") && t.contains("beside the tables"), "{t}");
            let r = way::call("ask_table", &json!({"file": "a.xlsx"}), h).unwrap().text;
            assert!(r.contains("Oven") && r.contains("1250"), "{r}");
            // (a .docx and its kin are zip archives: nothing of the owner's PC stands in them)
            let user = std::env::var("USERNAME").unwrap_or_default();
            for n in ["a.docx", "a.pptx", "a.xlsx"] {
                let z = super::super::zip::Zip::open(&ws.join(n)).unwrap();
                for name in z.names() {
                    let t = z.text(name);
                    assert!(!t.contains(":\\") && (user.is_empty() || !t.contains(&user)), "{n} {name}");
                }
            }
        });
    }
    #[test]
    fn a_pdf_is_printed_with_its_pages_and_without_the_owners_folders() {
        if !page::there() {
            return;
        }
        let html: &[u8] = b"<h1>Printed</h1><p>From a page</p><a href=\"other.html\">Next</a> <a href=\"https://example.com/x\">Out</a><img src=\"../secret.png\"><img src=\"https://example.com/i.png\">";
        at("make-pdf", &[("my plan.png", &png()), ("p.html", html), ("other.html", b"x"), ("t.csv", b"Name;Price\nOven;5\n")], |h, ws| {
            let long = format!("{TEXT}\n<!-- pagebreak -->\n\n## Second\n\nThe end");
            let a = as_model(h, 1568, false, h.room, |h| ask(&json!({"name": "a.pdf", "text": long}), h)).unwrap();
            assert!(a.text.contains("2 pages, 2 headings") && a.pictures.len() == 1, "{}", a.text);
            let r = way::call("open_document", &json!({"file": "a.pdf"}), h).unwrap().text;
            assert!(["Offer", "Alex", "Two", "Oven", "Second", "The end", "x < y", "1 / 2", "2 / 2"].iter().all(|w| r.contains(w)), "{r}");
            let t = make(h, json!({"name": "p.pdf", "from": "p.html"})).unwrap();
            assert!(t.contains("1 page") && t.contains("secret.png was not loaded") && t.contains("example.com/i.png was not loaded: there is no internet"), "{t}");
            let t = make(h, json!({"name": "t.pdf", "from": "t.csv", "wide": true})).unwrap();
            assert!(t.contains("1 page") && t.contains("1 table"), "{t}");
            for n in ["a.pdf", "p.pdf", "t.pdf"] {
                let b = String::from_utf8_lossy(&std::fs::read(ws.join(n)).unwrap()).to_lowercase();
                assert!(!b.contains("file:") && !b.contains("other.html"), "{n} says where it was made");
            }
            assert!(String::from_utf8_lossy(&std::fs::read(ws.join("p.pdf")).unwrap()).contains("https://example.com/x"));
        });
    }
    #[test]
    fn only_new_files_and_only_what_the_model_may_have() {
        at("make-may", &[("mine.docx", b"the owner's"), (".env.png", &png()), ("n.md", b"# From a note"), ("t.csv", b"A,B\n1,2\n"), ("x.docx", b"PK")], |h, ws| {
            std::fs::write(ws.parent().unwrap().join("out.png"), png()).unwrap();
            let e = make(h, json!({"name": "mine.docx", "text": "x"})).unwrap_err();
            assert!(e.contains("already a file") && std::fs::read(ws.join("mine.docx")).unwrap() == b"the owner's", "{e}");
            // made here in this chat: made anew, until the owner has changed it
            assert!(make(h, json!({"name": "b.docx", "text": "one"})).is_ok());
            let one = std::fs::read(ws.join("b.docx")).unwrap();
            assert!(make(h, json!({"name": "b.docx", "text": "two, and longer than before"})).is_ok() && std::fs::read(ws.join("b.docx")).unwrap() != one);
            // (Linux lets a file be replaced that another program has open)
            if cfg!(windows) {
                let _open = std::fs::File::open(ws.join("b.docx")).unwrap();
                let e = make(h, json!({"name": "b.docx", "text": "three"})).unwrap_err();
                assert!(e.contains("open in another program"), "{e}");
            }
            std::fs::write(ws.join("b.docx"), b"changed by the owner").unwrap();
            assert!(make(h, json!({"name": "b.docx", "text": "four"})).unwrap_err().contains("already a file") && std::fs::read(ws.join("b.docx")).unwrap() == b"changed by the owner");
            // pictures: none from outside, none that is closed, none from the internet
            let t = make(h, json!({"name": "c.docx", "text": "![a](../out.png) ![b](.env.png) ![c](https://example.com/c.png) ![d](file:///C:/d.png)\n\n![a](../out.png)\n\n![b](.env.png)\n\n![c](https://example.com/c.png)"})).unwrap();
            assert!(["../out.png (", ".env.png (", "https://example.com/c.png (only pictures of the folder"].iter().all(|w| t.contains(w)), "{t}");
            assert!(!super::super::zip::Zip::open(&ws.join("c.docx")).unwrap().names().any(|n| n.contains("media")));
            for (v, why) in [
                (json!({"name": "a.exe", "text": "x"}), "must end with"),
                (json!({"name": "..\\a.docx", "text": "x"}), "plain name"),
                (json!({"name": "a.docx"}), "Say what is to be in it"),
                (json!({"name": "a.docx", "text": "x", "from": "n.md"}), "not both"),
                (json!({"name": "a.docx", "from": "../out.md"}), ""),
                (json!({"name": "a.docx", "from": "x.docx"}), "cannot be made into another file"),
                (json!({"name": "a.xlsx", "text": "no table"}), "no table in it"),
            ] {
                let e = make(h, v.clone()).unwrap_err();
                assert!(e.contains(why), "{v}: {e}");
            }
            assert!(!ws.join("a.docx").exists() && !ws.join("a.xlsx").exists());
            let t = make(h, json!({"name": "n.docx", "from": "n.md"})).unwrap();
            assert!(t.contains("1 heading"), "{t}");
            let t = make(h, json!({"name": "t.xlsx", "from": "t.csv"})).unwrap();
            assert!(t.contains("1 sheet: t"), "{t}");
            // a role that only reads is not offered it
            assert!((TOOL.fits)(h) && !(TOOL.fits)(&Here { writes: false, ..h.clone() }) && !(TOOL.fits)(&Here { cwd: Default::default(), ..h.clone() }));
        });
    }
    /// the same words give a chart in every kind of file: with its numbers in the ones of Office, so that it can be changed there
    #[test]
    fn a_chart_is_a_real_one() {
        const C: &str = "# Year\n\n```chart\nbar Left over\n| Month | In | Left |\n|---|---|---|\n| Oct | 120 | =B2-20 |\n| Nov | 90 | -7 |\n```\n\n```chart\npie Nothing in it\n```\n";
        at("make-chart", &[], |h, ws| {
            for (n, dir) in [("a.docx", "word"), ("a.pptx", "ppt"), ("a.xlsx", "xl")] {
                let t = make(h, json!({"name": n, "text": C})).unwrap();
                assert!(t.contains("\"pie Nothing in it\" could not be drawn") && (n == "a.xlsx" || t.contains("1 chart")), "{t}");
                let z = super::super::zip::Zip::open(&ws.join(n)).unwrap();
                let c = z.text(&format!("{dir}/charts/chart1.xml"));
                assert!(c.contains("<c:v>100</c:v>") && c.contains("<c:v>-7</c:v>") && c.contains("Left over") && c.contains("!$C$2:$C$3"), "{c}");
                // (every part a part names is there, but what lies on the internet)
                let all: Vec<String> = z.names().map(String::from).collect();
                for r in all.iter().filter(|r| r.ends_with(".rels") && r.contains("chart")) {
                    let base = r.split("/_rels/").next().unwrap();
                    for to in z.text(r).split("Target=\"").skip(1).map(|t| t.split('"').next().unwrap().to_string()) {
                        let to = to.strip_prefix("../").map_or(format!("{base}/{to}"), |t| format!("{}/{t}", base.rsplit_once('/').unwrap().0));
                        assert!(all.contains(&to), "{n}: {r} names {to}");
                    }
                }
                assert_eq!(all.iter().any(|n| n.ends_with("embeddings/numbers1.xlsx")), dir != "xl", "{all:?}");
            }
            let r = way::call("ask_table", &json!({"file": "a.xlsx"}), h).unwrap().text;
            assert!(r.contains("Oct") && r.contains("100"), "{r}");
            if page::there() {
                let t = make(h, json!({"name": "a.pdf", "text": C})).unwrap();
                assert!(t.contains("1 chart"), "{t}");
                let r = way::call("open_document", &json!({"file": "a.pdf"}), h).unwrap().text;
                assert!(["Left over", "Oct", "Nov", "Left"].iter().all(|w| r.contains(w)), "{r}");
            }
        });
    }
    /// a photo knows where it was taken; the file that is made from it does not
    #[test]
    fn a_photo_goes_in_without_what_it_knows() {
        let p = crate::media::Pix { w: 64, h: 64, rgba: (0..64 * 64u32).flat_map(|i| [(i * 7919 % 251) as u8, (i * 31 % 241) as u8, (i % 239) as u8, 255]).collect() };
        let mut j = crate::media::jpeg(&p).unwrap();
        let place = b"Exif\0\0GPS 52.5200 N 13.4050 E Phone of the owner";
        let mut seg = vec![0xff, 0xe1];
        seg.extend(((place.len() + 2) as u16).to_be_bytes());
        seg.extend(place);
        j.splice(2..2, seg);
        at("make-photo", &[("photo.jpg", &j)], |h, ws| {
            assert!(make(h, json!({"name": "a.docx", "text": "![Photo](photo.jpg)"})).unwrap().contains("1 picture"));
            let z = super::super::zip::Zip::open(&ws.join("a.docx")).unwrap();
            let all: Vec<u8> = z.names().filter_map(|n| z.read(n)).flatten().collect();
            let has = |w: &[u8]| all.windows(w.len()).any(|x| x == w);
            assert!(!has(b"GPS") && !has(b"Phone of the owner") && z.names().any(|n| n.contains("media/")), "{:?}", z.names().collect::<Vec<_>>());
        });
    }
}
