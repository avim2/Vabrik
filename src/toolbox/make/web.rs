// A page for printing from Markdown (md.rs): what becomes a PDF. The same look as the Word file has (docx.rs).
use super::chart;
use super::md::{Al, Block, Run, words};
use super::office::esc;

/// a picture for the page, as "data:image/png;base64,..."
pub type Pic<'a> = &'a mut dyn FnMut(&str) -> Result<String, String>;

const LOOK: &str = r#"
*{box-sizing:border-box}
html{font:11pt/1.42 Calibri,Carlito,"Segoe UI","Yu Gothic UI",sans-serif;color:#1b2233;-webkit-print-color-adjust:exact;print-color-adjust:exact}
body{margin:0;overflow-wrap:break-word}
h1,h2,h3,h4,h5,h6{color:#1f2a44;line-height:1.2;margin:1.25em 0 .35em;break-after:avoid;break-inside:avoid}
h1{font-size:21pt;margin-top:0}h2{font-size:15pt}h3{font-size:12.5pt}h4,h5,h6{font-size:11pt}
p{margin:0 0 .65em;orphans:2;widows:2}
ul,ol{margin:0 0 .65em;padding-left:1.9em}li{margin:.12em 0}li>ul,li>ol{margin:.12em 0}
li.box{list-style:none;margin-left:-1.45em}li.box>span{display:inline-block;width:1.45em;font-family:"Segoe UI Symbol",sans-serif}
a{color:#1f5fc4}
code{font:.92em Consolas,"MS Gothic",monospace;background:#eef1f6;padding:.05em .25em;border-radius:2pt}
pre{font:9pt/1.35 Consolas,"MS Gothic",monospace;background:#f2f4f8;padding:7pt 9pt;margin:0 0 .9em;white-space:pre-wrap;overflow-wrap:anywhere;border-radius:3pt}pre code{all:unset}
blockquote{margin:0 0 .65em;padding:.1em 0 .1em 11pt;border-left:3pt solid #bcc5d6;color:#4d5872}blockquote>:last-child{margin-bottom:0}
table{border-collapse:collapse;width:100%;margin:0 0 1em;border-top:1pt solid #9aa5b8;border-bottom:1pt solid #9aa5b8;font-size:10.5pt}
thead{display:table-header-group}th{background:#eef1f6}th,td{padding:3.5pt 6.5pt;text-align:left;vertical-align:top;border-bottom:.5pt solid #d9dee8}tr{break-inside:avoid}
th.n,td.n{text-align:right;font-variant-numeric:tabular-nums}th.m,td.m{text-align:center}
figure{margin:0 0 .9em;break-inside:avoid}figure img{display:block;max-width:100%;max-height:210mm}figcaption{font-size:9.5pt;font-style:italic;color:#4d5872;margin-top:3pt}
hr{border:0;border-top:.75pt solid #9aa5b8;margin:1em 0}
.page{break-after:page}
"#;

/// Back: the page, and what could not be put into it, in words
pub fn make(l: &[Block], title: &str, paper: &str, picture: Pic) -> (String, Vec<String>) {
    let mut w = Web { o: String::new(), left: vec![], picture };
    w.blocks(l);
    let first = l.iter().find_map(|b| if let Block::Head(_, r) = b { Some(words(r)) } else { None }).unwrap_or_default();
    let sheet = format!("@page{{size:{paper};margin:21mm 23mm 19mm;@bottom-right{{content:counter(page) \" / \" counter(pages);font:9pt Calibri,\"Segoe UI\",sans-serif;color:#5b6b84}}}}");
    (format!("<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title><style>{sheet}{LOOK}</style></head><body>{}</body></html>", esc(if title.is_empty() { &first } else { title }), w.o), w.left)
}
struct Web<'a> {
    o: String,
    left: Vec<String>,
    picture: Pic<'a>,
}
impl Web<'_> {
    fn runs(&mut self, l: &[Run]) {
        for r in l {
            let mut t = esc(&r.text).replace('\n', "<br>");
            for (on, tag) in [(r.code, "code"), (r.bold, "b"), (r.italic, "i"), (r.strike, "s")] {
                if on {
                    t = format!("<{tag}>{t}</{tag}>");
                }
            }
            self.o += &match &r.link {
                Some(u) => format!("<a href=\"{}\">{t}</a>", esc(u)),
                None => t,
            };
        }
    }
    fn blocks(&mut self, l: &[Block]) {
        // the lists that are open: is it numbered?
        let mut open: Vec<bool> = vec![];
        for b in l {
            if !matches!(b, Block::Item { .. }) {
                self.shut(&mut open, 0);
            }
            match b {
                Block::Head(n, r) => {
                    let n = (*n).clamp(1, 6);
                    self.o += &format!("<h{n}>");
                    self.runs(r);
                    self.o += &format!("</h{n}>");
                }
                Block::Text(r) => {
                    self.o += "<p>";
                    self.runs(r);
                    self.o += "</p>";
                }
                Block::Item { depth, number, first, tick, runs } => {
                    let d = (*depth).min(8) + 1;
                    self.shut(&mut open, d);
                    // (another kind of list, or a new one that begins at its own number)
                    if open.len() == d && (open[d - 1] != number.is_some() || *first) {
                        self.shut(&mut open, d - 1);
                    }
                    if open.len() == d {
                        self.o += "</li>";
                    }
                    while open.len() < d {
                        let last = open.len() + 1 == d;
                        self.o += &match number {
                            Some(n) if last => format!("<ol start=\"{n}\">"),
                            _ => "<ul>".to_string(),
                        };
                        open.push(last && number.is_some());
                        if !last {
                            self.o += "<li class=\"box\">";
                        }
                    }
                    self.o += &match tick {
                        Some(t) => format!("<li class=\"box\"><span>{}</span>", if *t { '\u{2611}' } else { '\u{2610}' }),
                        None => "<li>".to_string(),
                    };
                    self.runs(runs);
                }
                Block::Quote(q) => {
                    self.o += "<blockquote>";
                    self.blocks(q);
                    self.o += "</blockquote>";
                }
                Block::Code(lang, t) if chart::is(lang) => match chart::alone(lang, t) {
                    Ok((c, told)) => {
                        self.left.extend(told);
                        self.o += &format!("<figure>{}</figure>", c.svg());
                    }
                    Err(e) => {
                        self.left.push(chart::not(t, &e));
                        self.blocks(&chart::text(t));
                    }
                },
                Block::Code(_, t) => self.o += &format!("<pre>{}</pre>", esc(t.trim_end_matches('\n'))),
                Block::Table(al, rows) => {
                    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
                    self.o += "<table>";
                    for (i, r) in rows.iter().enumerate() {
                        let tag = if i == 0 { "th" } else { "td" };
                        self.o += match i {
                            0 => "<thead><tr>",
                            1 => "<tbody><tr>",
                            _ => "<tr>",
                        };
                        for c in 0..n {
                            self.o += &format!("<{tag}{}>", match al.get(c) {
                                Some(Al::Right) => " class=\"n\"",
                                Some(Al::Middle) => " class=\"m\"",
                                _ => "",
                            });
                            self.runs(r.get(c).map_or(&[][..], |c| c));
                            self.o += &format!("</{tag}>");
                        }
                        self.o += if i == 0 { "</tr></thead>" } else { "</tr>" };
                    }
                    self.o += if rows.len() > 1 { "</tbody></table>" } else { "</table>" };
                }
                Block::Picture { src, alt } => match (self.picture)(src) {
                    Ok(u) => self.o += &format!("<figure><img src=\"{}\" alt=\"{}\">{}</figure>", esc(&u), esc(alt), if alt.is_empty() { String::new() } else { format!("<figcaption>{}</figcaption>", esc(alt)) }),
                    Err(e) => {
                        self.left.push(format!("the picture {src} ({e})"));
                        self.o += &format!("<p><i>[Picture: {}]</i></p>", esc(if alt.is_empty() { src } else { alt }));
                    }
                },
                Block::Rule => self.o += "<hr>",
                Block::Page => self.o += "<div class=\"page\"></div>",
            }
        }
        self.shut(&mut open, 0);
    }
    fn shut(&mut self, open: &mut Vec<bool>, to: usize) {
        while open.len() > to {
            self.o += if open.pop() == Some(true) { "</li></ol>" } else { "</li></ul>" };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::md::blocks;
    fn page(t: &str) -> String {
        let (h, _) = super::make(&blocks(t), "", "A4", &mut |s| if s == "a.png" { Ok("data:x".into()) } else { Err("it is not there".into()) });
        h.split_once("<body>").unwrap().1.trim_end_matches("</body></html>").to_string()
    }
    #[test]
    fn lists_are_nested_and_closed() {
        assert_eq!(page("- a\n- b\n  1. c\n  2. d\n- e"), "<ul><li>a</li><li>b<ol start=\"1\"><li>c</li><li>d</li></ol></li><li>e</li></ul>");
        assert_eq!(page("3. a\n4. b\n\ntext\n\n1. c"), "<ol start=\"3\"><li>a</li><li>b</li></ol><p>text</p><ol start=\"1\"><li>c</li></ol>");
        assert_eq!(page("- [x] a\n- b"), "<ul><li class=\"box\"><span>\u{2611}</span>a</li><li>b</li></ul>");
    }
    #[test]
    fn what_a_text_says_is_text() {
        assert_eq!(page("a <script>x</script> & **b**\n\n![p](a.png)\n\n![q \"<](b.png)"), "<p>a &lt;script&gt;x&lt;/script&gt; &amp; <b>b</b></p><figure><img src=\"data:x\" alt=\"p\"><figcaption>p</figcaption></figure><p><i>[Picture: q &quot;&lt;]</i></p>");
        assert_eq!(page("| A | B |\n|:-:|--:|\n| 1 |"), "<table><thead><tr><th class=\"m\">A</th><th class=\"n\">B</th></tr></thead><tbody><tr><td class=\"m\">1</td><td class=\"n\"></td></tr></tbody></table>");
    }
}
