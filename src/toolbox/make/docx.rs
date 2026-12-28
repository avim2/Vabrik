// A Word file from Markdown (md.rs): headings that Word knows as headings, real lists and tables, links, pictures. Whoever gets it can go on
// writing in it: looks come from its styles, not from each word.
use super::chart::{self, Chart};
use super::md::{Al, Block, Run, words};
use super::office::{Parts, REL, chart_at, esc};
use std::collections::HashMap;

/// a picture for the file: its bytes (png or jpg), its size in points on a screen
pub struct Pic {
    pub bytes: Vec<u8>,
    pub jpg: bool,
    pub wide: u32,
    pub high: u32,
}
/// what the file is made for
pub struct Page {
    /// in twentieths of a point (A4: 11906 x 16838, Letter: 12240 x 15840)
    pub wide: u32,
    pub high: u32,
    pub title: String,
    /// "2026-12-25T21:00:00Z"
    pub when: String,
}
const MARGIN: u32 = 1304;
const W: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

struct Doc<'a> {
    body: String,
    links: Vec<String>,
    /// the same by their address: there can be very many
    had: HashMap<String, usize>,
    charts: Vec<Chart>,
    pics: Vec<Pic>,
    /// one for each numbered list, with the number it begins with
    lists: Vec<(usize, u32)>,
    page: &'a Page,
    picture: &'a mut dyn FnMut(&str) -> Result<Pic, String>,
    left: Vec<String>,
}
/// Back: the file, and what could not be put into it, in words
pub fn make(l: &[Block], page: &Page, picture: &mut dyn FnMut(&str) -> Result<Pic, String>) -> (Vec<u8>, Vec<String>) {
    let mut d = Doc { body: String::new(), links: vec![], had: HashMap::new(), charts: vec![], pics: vec![], lists: vec![], page, picture, left: vec![] };
    d.blocks(l, "", 0);
    let mut p = Parts::default();
    let ns = format!("xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"{REL}\"");
    let doc = format!(
        "<w:document {ns} xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><w:body>{}<w:sectPr><w:pgSz w:w=\"{}\" w:h=\"{}\"/><w:pgMar w:top=\"{m}\" w:right=\"{m}\" w:bottom=\"{m}\" w:left=\"{m}\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        d.body, page.wide, page.high, m = MARGIN
    );
    p.xml("word/document.xml", &format!("{W}.document.main+xml"), doc);
    p.xml("word/styles.xml", &format!("{W}.styles+xml"), format!("<w:styles {ns}>{}</w:styles>", styles()));
    p.xml("word/numbering.xml", &format!("{W}.numbering+xml"), format!("<w:numbering {ns}>{}</w:numbering>", numbering(&d.lists)));
    p.xml("word/settings.xml", &format!("{W}.settings+xml"), format!("<w:settings {ns}><w:defaultTabStop w:val=\"708\"/><w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>"));
    let mut r: Vec<(String, String, String, bool)> = [("styles", "styles.xml"), ("numbering", "numbering.xml"), ("settings", "settings.xml")].iter().enumerate().map(|(i, x)| (format!("rId{}", i + 1), x.0.into(), x.1.into(), false)).collect();
    r.extend(d.links.iter().enumerate().map(|(i, u)| (format!("link{i}"), "hyperlink".into(), u.clone(), true)));
    for (i, x) in d.pics.into_iter().enumerate() {
        let name = format!("media/picture{}.{}", i + 1, if x.jpg { "jpg" } else { "png" });
        p.raw(&format!("word/{name}"), x.bytes);
        r.push((format!("pic{i}"), "image".into(), name, false));
    }
    for (i, c) in d.charts.iter().enumerate() {
        p.chart("word", i + 1, c, &page.when);
        r.push((format!("chart{}", i + 1), "chart".into(), format!("charts/chart{}.xml", i + 1), false));
    }
    p.rels("word/document.xml", &r);
    let first = l.iter().find_map(|b| if let Block::Head(_, r) = b { Some(words(r)) } else { None });
    p.props(if page.title.is_empty() { first.as_deref().unwrap_or("") } else { &page.title }, &page.when);
    (p.file("word/document.xml"), d.left)
}
impl Doc<'_> {
    fn para(&mut self, style: &str, more: &str, l: &[Run]) {
        let s = if style.is_empty() { String::new() } else { format!("<w:pStyle w:val=\"{style}\"/>") };
        let r = self.runs(l);
        self.body += &format!("<w:p><w:pPr>{s}{more}</w:pPr>{r}</w:p>");
    }
    fn runs(&mut self, l: &[Run]) -> String {
        let mut o = String::new();
        for r in l {
            let mut p = String::new();
            // (in the order that Word's rules ask for)
            if r.code {
                p += "<w:rStyle w:val=\"CodeWords\"/>";
            } else if r.link.is_some() {
                p += "<w:rStyle w:val=\"Hyperlink\"/>";
            }
            for (on, t) in [(r.bold, "<w:b/>"), (r.italic, "<w:i/>"), (r.strike, "<w:strike/>")] {
                if on {
                    p += t;
                }
            }
            let t: String = r.text.split('\n').map(|t| if t.is_empty() { String::new() } else { format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(t)) }).collect::<Vec<_>>().join("<w:br/>");
            let t = format!("<w:r>{}{t}</w:r>", if p.is_empty() { String::new() } else { format!("<w:rPr>{p}</w:rPr>") });
            match &r.link {
                Some(u) => {
                    let i = *self.had.entry(u.clone()).or_insert_with(|| {
                        self.links.push(u.clone());
                        self.links.len() - 1
                    });
                    o += &format!("<w:hyperlink r:id=\"link{i}\">{t}</w:hyperlink>");
                }
                None => o += &t,
            }
        }
        o
    }
    fn blocks(&mut self, l: &[Block], style: &str, deep: u32) {
        let moved = |n: u32| if n == 0 { String::new() } else { format!("<w:ind w:left=\"{}\"/>", n * 360) };
        for (i, b) in l.iter().enumerate() {
            match b {
                // (one title at the top of a file is its title)
                Block::Head(1, r) if i == 0 && deep == 0 && l.iter().filter(|x| matches!(x, Block::Head(1, _))).count() == 1 => self.para("Title", "", r),
                Block::Head(n, r) => self.para(&format!("Heading{n}"), "", r),
                Block::Text(r) => self.para(style, &moved(deep.saturating_sub(1)), r),
                Block::Item { depth, number, first, tick, runs } => {
                    let num = match number {
                        None => 1,
                        Some(n) => {
                            // a list that goes on after a deeper one keeps its count
                            if *first || !self.lists.iter().any(|x| x.0 == *depth) {
                                self.lists.push((*depth, *n));
                            }
                            2 + self.lists.iter().rposition(|x| x.0 == *depth).unwrap_or(0)
                        }
                    };
                    let mut r = runs.clone();
                    if let Some(t) = tick {
                        r.insert(0, Run { text: if *t { "\u{2612}\u{2002}" } else { "\u{2610}\u{2002}" }.into(), ..Run::default() });
                    }
                    let d = (*depth).min(8);
                    // (a point with a box has no dot before it; the last one has the space of a paragraph below it)
                    let air = if matches!(l.get(i + 1), Some(Block::Item { .. })) { "" } else { "<w:spacing w:after=\"160\"/>" };
                    let more = match tick {
                        Some(_) => format!("{air}<w:ind w:left=\"{}\" w:hanging=\"360\"/>", 720 + d * 360),
                        None => format!("<w:numPr><w:ilvl w:val=\"{d}\"/><w:numId w:val=\"{num}\"/></w:numPr>{air}"),
                    };
                    self.para("ListParagraph", &more, &r);
                }
                Block::Quote(q) => self.blocks(q, "Quote", deep + 1),
                Block::Code(lang, t) if chart::is(lang) => match chart::alone(lang, t) {
                    Ok((c, told)) => {
                        self.left.extend(told);
                        self.chart(c);
                    }
                    Err(e) => {
                        self.left.push(chart::not(t, &e));
                        self.blocks(&chart::text(t), style, deep);
                    }
                },
                Block::Code(_, t) => {
                    let r = [Run { text: t.replace('\t', "    "), ..Run::default() }];
                    self.para("Code", "", &r);
                }
                Block::Table(al, rows) => self.table(al, rows),
                Block::Picture { src, alt } => self.draw(src, alt),
                Block::Rule => self.para("", "<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"BFBFBF\"/></w:pBdr>", &[]),
                Block::Page => self.body += "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>",
            }
        }
    }
    fn table(&mut self, al: &[Al], rows: &[Vec<Vec<Run>>]) {
        let room = self.page.wide - 2 * MARGIN;
        // as wide as their longest words ask for, each with a fair least
        let most: Vec<f64> = (0..al.len()).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|c| words(c).chars().count()).max().unwrap_or(0).clamp(4, 60) as f64).collect();
        let sum: f64 = most.iter().sum();
        let wide: Vec<u32> = most.iter().map(|m| (m / sum * room as f64) as u32).collect();
        self.body += "<w:tbl><w:tblPr><w:tblStyle w:val=\"DeskTable\"/><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblLook w:val=\"0020\" w:firstRow=\"1\"/></w:tblPr><w:tblGrid>";
        self.body += &wide.iter().map(|w| format!("<w:gridCol w:w=\"{w}\"/>")).collect::<String>();
        self.body += "</w:tblGrid>";
        for (i, row) in rows.iter().enumerate() {
            self.body += "<w:tr><w:trPr><w:cantSplit/>";
            // (the head comes again on the next page)
            self.body += if i == 0 { "<w:tblHeader/></w:trPr>" } else { "</w:trPr>" };
            // (a short row gets its missing cells)
            for ((c, a), w) in row.iter().map(Vec::as_slice).chain(std::iter::repeat(&[][..])).zip(al).zip(&wide) {
                self.body += &format!("<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/></w:tcPr>");
                let j = match a {
                    Al::Left => "",
                    Al::Middle => "<w:jc w:val=\"center\"/>",
                    Al::Right => "<w:jc w:val=\"right\"/>",
                };
                self.para("TableText", j, c);
                self.body += "</w:tc>";
            }
            self.body += "</w:tr>";
        }
        // (Word wants a line after a table; it is small)
        self.body += "</w:tbl><w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"60\" w:line=\"120\" w:lineRule=\"exact\"/></w:pPr></w:p>";
    }
    fn draw(&mut self, src: &str, alt: &str) {
        let p = match (self.picture)(src) {
            Ok(p) if p.wide > 0 && p.high > 0 => p,
            Ok(_) => return self.missing(src, alt, "it has no size"),
            Err(e) => return self.missing(src, alt, &e),
        };
        // 96 points of a screen are an inch of 914,400; never wider than the text, never higher than most of a page
        let (w, h) = (p.wide as f64 * 9525.0, p.high as f64 * 9525.0);
        let (rw, rh) = ((self.page.wide - 2 * MARGIN) as f64 * 635.0, (self.page.high - 2 * MARGIN) as f64 * 635.0 * 0.85);
        let s = (rw / w).min(rh / h).min(1.0);
        let (w, h, i) = ((w * s) as u64, (h * s) as u64, self.pics.len());
        self.pics.push(p);
        self.body += &format!(
            "<w:p><w:pPr><w:keepNext/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{w}\" cy=\"{h}\"/><wp:docPr id=\"{n}\" name=\"Picture {n}\" descr=\"{}\"/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"Picture {n}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"pic{i}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
            esc(alt),
            n = i + 1
        );
        if !alt.is_empty() {
            self.para("Caption", "", &[Run { text: alt.into(), ..Run::default() }]);
        }
    }
    fn chart(&mut self, c: Chart) {
        // (as wide as the text)
        let (w, h) = ((self.page.wide - 2 * MARGIN) as f64 * 635.0, c.high() * 12_700.0);
        let h = h.min((self.page.high - 2 * MARGIN) as f64 * 635.0 * 0.85);
        let n = self.charts.len() + 1;
        self.body += &format!(
            "<w:p><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{}\" cy=\"{}\"/><wp:docPr id=\"{}\" name=\"Chart {n}\" descr=\"{}\"/><wp:cNvGraphicFramePr/>{}</wp:inline></w:drawing></w:r></w:p>",
            w as u64,
            h as u64,
            1000 + n,
            esc(&c.alt()),
            chart_at(&format!("chart{n}"))
        );
        self.charts.push(c);
    }
    fn missing(&mut self, src: &str, alt: &str, why: &str) {
        self.left.push(format!("the picture {src} ({why})"));
        self.para("", "", &[Run { text: format!("[Picture: {}]", if alt.is_empty() { src } else { alt }), italic: true, ..Run::default() }]);
    }
}
fn numbering(lists: &[(usize, u32)]) -> String {
    let lvl = |n: usize, kind: &str, text: &str, font: &str| format!("<w:lvl w:ilvl=\"{n}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{kind}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr>{font}</w:lvl>", 720 + n * 360);
    let dots: String = (0..9).map(|n| lvl(n, "bullet", ["\u{2022}", "\u{25e6}", "\u{25aa}"][n % 3], "")).collect();
    let nums: String = (0..9).map(|n| lvl(n, ["decimal", "lowerLetter", "lowerRoman"][n % 3], &format!("%{}.", n + 1), "")).collect();
    let each: String = lists.iter().enumerate().map(|(i, (d, from))| format!("<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\"{}\"><w:startOverride w:val=\"{from}\"/></w:lvlOverride></w:num>", i + 2, (*d).min(8))).collect();
    format!("<w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{dots}</w:abstractNum><w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"multilevel\"/>{nums}</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>{each}")
}
fn styles() -> String {
    // (letters of East Asia have fonts of their own, one of them with letters of one width for code)
    let font = |f: &str| format!("<w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:eastAsia=\"{}\" w:cs=\"{f}\"/>", if f == "Consolas" { "MS Gothic" } else { "Yu Gothic" });
    let para = |id: &str, name: &str, base: &str, next: &str, p: &str, r: &str| format!("<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/>{}{}<w:qFormat/><w:pPr>{p}</w:pPr><w:rPr>{r}</w:rPr></w:style>", if base.is_empty() { String::new() } else { format!("<w:basedOn w:val=\"{base}\"/>") }, if next.is_empty() { String::new() } else { format!("<w:next w:val=\"{next}\"/>") });
    let mut s = format!("<w:docDefaults><w:rPrDefault><w:rPr>{}<w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"140\" w:line=\"271\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>", font("Calibri"));
    s += "<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style><w:style w:type=\"character\" w:default=\"1\" w:styleId=\"DefaultParagraphFont\"><w:name w:val=\"Default Paragraph Font\"/></w:style>";
    s += "<w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/><w:tblCellMar><w:top w:w=\"0\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>";
    s += &para("Title", "Title", "Normal", "Normal", "<w:keepNext/><w:spacing w:before=\"0\" w:after=\"240\" w:line=\"240\" w:lineRule=\"auto\"/>", "<w:b/><w:color w:val=\"1F2A3C\"/><w:sz w:val=\"44\"/><w:szCs w:val=\"44\"/>");
    for (i, (size, before)) in [(32, 360), (27, 300), (24, 240), (22, 200), (22, 200), (22, 200)].iter().enumerate() {
        s += &para(&format!("Heading{}", i + 1), &format!("heading {}", i + 1), "Normal", "Normal", &format!("<w:keepNext/><w:keepLines/><w:spacing w:before=\"{before}\" w:after=\"100\" w:line=\"240\" w:lineRule=\"auto\"/><w:outlineLvl w:val=\"{i}\"/>"), &format!("<w:b/>{}<w:color w:val=\"1F2A3C\"/><w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/>", if i > 3 { "<w:i/>" } else { "" }));
    }
    s += &para("ListParagraph", "List Paragraph", "Normal", "", "<w:spacing w:after=\"60\"/>", "");
    s += &para("Quote", "Quote", "Normal", "", "<w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"10\" w:color=\"BFC7D5\"/></w:pBdr><w:ind w:left=\"280\"/>", "<w:color w:val=\"4A5568\"/>");
    s += &para("Caption", "caption", "Normal", "Normal", "<w:spacing w:after=\"200\"/>", "<w:i/><w:color w:val=\"5A6475\"/><w:sz w:val=\"19\"/>");
    s += &para("TableText", "Table Text", "Normal", "", "<w:spacing w:before=\"50\" w:after=\"50\" w:line=\"240\" w:lineRule=\"auto\"/>", "<w:sz w:val=\"21\"/>");
    s += &para("Code", "Code", "Normal", "", "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F3F4F7\"/><w:spacing w:before=\"80\" w:after=\"180\" w:line=\"250\" w:lineRule=\"auto\"/>", &format!("{}<w:noProof/><w:sz w:val=\"19\"/>", font("Consolas")));
    s += &format!("<w:style w:type=\"character\" w:styleId=\"CodeWords\"><w:name w:val=\"Code Words\"/><w:rPr>{}<w:noProof/><w:sz w:val=\"20\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F3F4F7\"/></w:rPr></w:style>", font("Consolas"));
    s += "<w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:rPr><w:color w:val=\"0B57C2\"/><w:u w:val=\"single\"/></w:rPr></w:style>";
    s += "<w:style w:type=\"table\" w:styleId=\"DeskTable\"><w:name w:val=\"Desk Table\"/><w:basedOn w:val=\"TableNormal\"/><w:tblPr><w:tblBorders><w:top w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"9AA5B8\"/><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"9AA5B8\"/><w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"D5DAE3\"/></w:tblBorders></w:tblPr><w:tblStylePr w:type=\"firstRow\"><w:rPr><w:b/></w:rPr><w:tcPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"EEF1F6\"/></w:tcPr></w:tblStylePr></w:style>";
    s
}

#[cfg(test)]
mod tests {
    use super::super::{md::blocks, pptx, web, xlsx};
    use super::*;
    fn all(l: &[Block]) -> [(String, String); 3] {
        let when = "2026-12-25T21:00:00Z";
        let page = Page { wide: 11_906, high: 16_838, title: String::new(), when: when.into() };
        let none = || Err("it is not there".to_string());
        let body = |f: &[u8], name: &str| super::super::office::part(f, name);
        let (a, la) = make(l, &page, &mut |_| none());
        let (b, _, lb) = pptx::make(l, "", when, &mut |_| none());
        let (c, lc) = web::make(l, "", "A4", &mut |_| Err("it is not there".into()));
        [(body(&a, "word/document.xml"), la.join(" ")), (body(&b, "ppt/slides/slide1.xml"), lb.join(" ")), (c, lc.join(" "))]
    }
    /// charts that cannot be drawn and lie in each other: each kind of file has their text, and none of them ends the app
    #[test]
    fn a_chart_in_a_chart_is_tried_once() {
        std::thread::Builder::new().stack_size(1 << 20).spawn(|| {
            for t in ["```chart\n".repeat(50_000), "> ```chart\n".repeat(50_000), "```chart\n> ```chart\n".repeat(20_000)] {
                for (_, left) in all(&blocks(&format!("# A\n\n{t}"))) {
                    assert!(left.matches("could not be drawn").count() == 1, "{}", left.chars().take(300).collect::<String>());
                }
            }
        }).unwrap().join().unwrap();
        for (body, _) in all(&blocks("# A\n\n```chart\nwords of it\n```\n")) {
            assert!(body.contains("words of it"));
        }
    }
    /// a CSV file whose rows are not equally long, and one that is all width
    #[test]
    fn a_short_row_gets_its_cells() {
        for (body, _) in all(&[Block::Head(1, vec![Run { text: "T".into(), ..Run::default() }]), xlsx::as_block(&xlsx::csv("a,b,c\n1,2\n4,5,6\n7\n"))]) {
            assert!(["a", "c", "2", "6", "7"].iter().all(|w| body.contains(&format!(">{w}<"))), "{body}");
            assert!([body.matches("<w:tc>").count(), body.matches("<a:tc>").count(), body.matches("</td>").count() + body.matches("</th>").count()].contains(&12), "{body}");
        }
        let began = std::time::Instant::now();
        let Block::Table(al, _) = xlsx::as_block(&xlsx::csv(&format!("{}\n{}", ",a".repeat(700_000), "a\n".repeat(700_000)))) else { panic!() };
        assert!(al.len() == 700_001 && began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
    }
    /// long lines, very many links: each takes a moment, not minutes
    #[test]
    fn nothing_takes_minutes() {
        let began = std::time::Instant::now();
        let links: String = (0..150_000).map(|i| format!("[a](https://a.b/{i})\n")).collect();
        for t in ["<!---->".repeat(570_000), format!("{}\n{}", "`".repeat(2_000_000), "a\n".repeat(1_000_000)), links, format!("```chart\nbar x\n| a | b |\n|---|--:|\n| {} | 1 |\n| c | 2 |\n```", "w".repeat(1_000_000))] {
            let l = blocks(&t);
            make(&l, &Page { wide: 11_906, high: 16_838, title: String::new(), when: "2026-12-25T21:00:00Z".into() }, &mut |_| Err("no".into()));
            web::make(&l, "", "A4", &mut |_| Err("no".into()));
        }
        assert!(began.elapsed().as_secs() < 60, "{:?}", began.elapsed());
    }
}
