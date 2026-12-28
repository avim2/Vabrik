// Slides from Markdown (md.rs): each heading begins one, so does ---. Titles and texts lie in the places the design has for them, so the
// owner can give the whole thing another look in PowerPoint. What does not fit on a slide goes on on the next one, never off its edge.
use super::chart::{self, Chart};
use super::docx::Pic;
use super::md::{Al, Block, Run, words};
use super::office::{Parts, REL, chart_at, esc};

const P: &str = "application/vnd.openxmlformats-officedocument.presentationml";
const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
/// the slide in points, and the place below its title
const WIDE: f64 = 960.0;
const HIGH: f64 = 540.0;
const SIDE: f64 = 52.0;
const TOP: f64 = 118.0;
/// where a slide without a title begins, and what stays free below
const BARE: f64 = 48.0;
const FOOT: f64 = 46.0;
const ROOM: f64 = HIGH - TOP - FOOT;
/// how large the words may be; the first at which all of it fits is taken, and if none does, it goes on on further slides at `SMALL`
const SIZES: [f64; 6] = [24.0, 22.0, 20.0, 18.0, 16.0, 14.0];
const SMALL: f64 = 18.0;

#[derive(Clone)]
enum Piece {
    /// one paragraph: how it begins (XML), how far in (points), its runs, code
    Para { look: String, inn: f64, runs: Vec<Run>, code: bool },
    /// head, row
    Row(usize, Vec<Vec<Run>>),
    Pic(usize, String),
}
enum Show {
    Pic(Pic),
    Chart(Chart),
}
struct Table {
    al: Vec<Al>,
    head: Vec<Vec<Run>>,
    wide: Vec<f64>,
}
struct Deck<'a> {
    slides: Vec<(String, Vec<(String, String, String, bool)>)>,
    pics: Vec<Show>,
    tables: Vec<Table>,
    picture: &'a mut dyn FnMut(&str) -> Result<Pic, String>,
    left: Vec<String>,
    /// where the content of this slide begins, and how much room there is
    top: f64,
    room: f64,
}
fn emu(p: f64) -> i64 {
    (p * 12700.0).round() as i64
}
fn at(x: f64, y: f64, w: f64, h: f64, tag: &str) -> String {
    format!("<{tag}:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></{tag}:xfrm>", emu(x), emu(y), emu(w), emu(h))
}
/// how many lines words take: letters are about half as wide as high, those of East Asia as wide as high
fn lines(l: &[Run], wide: f64, size: f64, code: bool) -> f64 {
    let one = |s: &str| -> f64 { s.chars().map(|c| if (c as u32) > 0x2e80 { 1.0 } else if code { 0.55 } else { 0.5 }).sum::<f64>() * size };
    words(l).split('\n').map(|s| (one(s) * 1.04 / wide).ceil().max(1.0)).sum()
}

/// Back: the file, how many slides, and what could not be put into it, in words
pub fn make(l: &[Block], title: &str, when: &str, picture: &mut dyn FnMut(&str) -> Result<Pic, String>) -> (Vec<u8>, usize, Vec<String>) {
    let mut d = Deck { slides: vec![], pics: vec![], tables: vec![], picture, left: vec![], top: TOP, room: ROOM };
    let heads = |n: usize| l.iter().filter(|b| matches!(b, Block::Head(k, _) if *k <= n)).count();
    // (a title and then only "### One", "### Two" means those as slides; below a "## Slide" they are its smaller headings)
    let deep = if heads(1) <= 1 && heads(2) == heads(1) && heads(3) >= heads(2) + 2 { 3 } else { 2 };
    let mut parts: Vec<(Vec<Run>, Vec<&Block>)> = vec![];
    let mut open = false;
    for b in l {
        match b {
            Block::Head(n, r) if *n <= deep => {
                // (--- and then a heading: one new slide, not two)
                if open && parts.last().is_some_and(|p| p.0.is_empty() && p.1.is_empty()) {
                    parts.last_mut().unwrap().0 = r.clone();
                } else {
                    parts.push((r.clone(), vec![]));
                }
                open = true;
            }
            Block::Rule | Block::Page => {
                parts.push((vec![], vec![]));
                open = true;
            }
            b => {
                if !open {
                    parts.push((vec![], vec![]));
                    open = true;
                }
                parts.last_mut().unwrap().1.push(b);
            }
        }
    }
    parts.retain(|p| !p.0.is_empty() || !p.1.is_empty());
    for (i, (head, l)) in parts.iter().enumerate() {
        let few = l.len() <= 3 && l.iter().all(|b| matches!(b, Block::Text(r) if words(r).chars().count() < 160));
        if !head.is_empty() && (l.is_empty() || (i == 0 && few)) {
            d.opening(head, l);
        } else {
            d.slide(head, l);
        }
    }
    let n = d.slides.len();
    let first = parts.iter().find(|p| !p.0.is_empty()).map(|p| words(&p.0)).unwrap_or_default();
    (d.file(if title.is_empty() { &first } else { title }, when), n, d.left)
}

/// what a place of the design holds
fn holder(id: usize, name: &str, ph: &str, place: &str, body: &str) -> String {
    format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name} {id}\"/><p:cNvSpPr>{}</p:cNvSpPr><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{place}</p:spPr><p:txBody><a:bodyPr>{}</a:bodyPr><a:lstStyle/>{body}</p:txBody></p:sp>", if ph.is_empty() { "" } else { "<a:spLocks noGrp=\"1\"/>" }, if place.is_empty() { "" } else { "<a:normAutofit/>" })
}
impl Deck<'_> {
    fn runs(&self, l: &[Run], size: f64, code: bool, rels: &mut Vec<(String, String, String, bool)>) -> String {
        let mut o = String::new();
        for r in l {
            let link = r.link.as_ref().map(|u| {
                let id = format!("link{}", rels.len());
                rels.push((id.clone(), "hyperlink".into(), u.clone(), true));
                format!("<a:hlinkClick r:id=\"{id}\"/>")
            });
            let look = format!(
                "<a:rPr{}{}{}{} dirty=\"0\">{}{}</a:rPr>",
                if size > 0.0 { format!(" sz=\"{}\"", (size * 100.0) as i64) } else { String::new() },
                if r.bold { " b=\"1\"" } else { "" },
                if r.italic { " i=\"1\"" } else { "" },
                if r.strike { " strike=\"sngStrike\"" } else { "" },
                if r.code || code { "<a:latin typeface=\"Consolas\"/><a:ea typeface=\"MS Gothic\"/><a:cs typeface=\"Consolas\"/>" } else { "" },
                link.unwrap_or_default()
            );
            for (i, t) in r.text.split('\n').enumerate() {
                if i > 0 {
                    o += "<a:br/>";
                }
                if !t.is_empty() {
                    o += &format!("<a:r>{look}<a:t>{}</a:t></a:r>", esc(&t.replace('\t', "    ")));
                }
            }
        }
        o
    }
    fn number(&self, id: usize) -> String {
        holder(id, "Slide Number", "<p:ph type=\"sldNum\" sz=\"quarter\" idx=\"12\"/>", "", &format!("<a:p><a:fld id=\"{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}\" type=\"slidenum\"><a:rPr dirty=\"0\"/><a:t>{}</a:t></a:fld></a:p>", self.slides.len() + 1))
    }
    fn done(&mut self, shapes: String, layout: usize, mut rels: Vec<(String, String, String, bool)>) {
        rels.insert(0, ("rId1".into(), "slideLayout".into(), format!("../slideLayouts/slideLayout{layout}.xml"), false));
        self.slides.push((format!("<p:sld {NS} xmlns:r=\"{REL}\"><p:cSld>{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>", tree(&shapes)), rels));
    }
    /// the first one, and one that only parts the others
    fn opening(&mut self, head: &[Run], l: &[&Block]) {
        let mut rels = vec![];
        let mut o = holder(2, "Title", "<p:ph type=\"ctrTitle\"/>", "", &format!("<a:p>{}</a:p>", self.runs(head, 0.0, false, &mut rels)));
        let t: String = l.iter().filter_map(|b| if let Block::Text(r) = b { Some(format!("<a:p>{}</a:p>", self.runs(r, 0.0, false, &mut rels))) } else { None }).collect();
        if !t.is_empty() {
            o += &holder(3, "Subtitle", "<p:ph type=\"subTitle\" idx=\"1\"/>", "", &t);
        }
        self.done(o, 1, rels);
    }
    fn pieces(&mut self, l: &[&Block], out: &mut Vec<Piece>, quoted: bool) {
        for b in l {
            let para = |look: &str, inn: f64, runs: Vec<Run>| Piece::Para { look: look.into(), inn, runs, code: false };
            let none = |inn: f64| format!(" marL=\"{}\" indent=\"0\"><a:buNone/>", emu(inn));
            match b {
                Block::Head(_, r) => out.push(para(&none(0.0), 0.0, r.iter().map(|r| Run { bold: true, ..r.clone() }).collect())),
                Block::Text(r) if quoted => out.push(para(&none(24.0), 24.0, r.iter().map(|r| Run { italic: true, ..r.clone() }).collect())),
                Block::Text(r) => out.push(para(&none(0.0), 0.0, r.clone())),
                Block::Item { depth, number, first: _, tick, runs } => {
                    let d = (*depth).min(8);
                    let inn = 24.0 * (d + 1) as f64 + if tick.is_some() { 6.0 } else { 0.0 };
                    let place = format!(" marL=\"{}\" indent=\"{}\" lvl=\"{d}\"", emu(inn), emu(if tick.is_some() { -28.0 } else { -22.0 }));
                    let look = match (number, tick) {
                        (_, Some(t)) => format!("{place}><a:buFont typeface=\"Segoe UI Symbol\"/><a:buChar char=\"{}\"/>", if *t { '\u{2611}' } else { '\u{2610}' }),
                        // (each says its number: a list may go on on the next slide)
                        (Some(n), _) => format!("{place}><a:buFont typeface=\"+mj-lt\"/><a:buAutoNum type=\"{}\" startAt=\"{}\"/>", ["arabicPeriod", "alphaLcPeriod", "romanLcPeriod"][d % 3], (*n).clamp(1, 32_767)),
                        _ => format!("{place}>"),
                    };
                    out.push(Piece::Para { look, inn, runs: runs.clone(), code: false });
                }
                Block::Quote(q) => self.pieces(&q.iter().collect::<Vec<_>>(), out, true),
                Block::Code(lang, t) if chart::is(lang) => match chart::alone(lang, t) {
                    Ok((c, told)) => {
                        self.left.extend(told);
                        self.pics.push(Show::Chart(c));
                        out.push(Piece::Pic(self.pics.len() - 1, String::new()));
                    }
                    Err(e) => {
                        self.left.push(chart::not(t, &e));
                        self.pieces(&chart::text(t).iter().collect::<Vec<_>>(), out, quoted);
                    }
                },
                Block::Code(_, t) => {
                    // (one paragraph: its lines stand close together)
                    out.push(Piece::Para { look: format!("{}", none(0.0)), inn: 0.0, runs: vec![Run { text: t.trim_end().into(), ..Run::default() }], code: true });
                }
                Block::Table(al, rows) => {
                    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    // (as wide as their longest cell needs, within reason)
                    let need: Vec<f64> = (0..n).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|c| words(c).chars().count()).max().unwrap_or(0).clamp(5, 44) as f64 + 3.0).collect();
                    let all: f64 = need.iter().sum();
                    self.tables.push(Table { al: al.clone(), head: rows[0].clone(), wide: need.iter().map(|w| w / all).collect() });
                    out.extend(rows[1..].iter().map(|r| Piece::Row(self.tables.len() - 1, r.clone())));
                    if rows.len() == 1 {
                        out.push(Piece::Row(self.tables.len() - 1, vec![]));
                    }
                }
                Block::Picture { src, alt } => match (self.picture)(src) {
                    Ok(p) => {
                        self.pics.push(Show::Pic(p));
                        out.push(Piece::Pic(self.pics.len() - 1, alt.clone()));
                    }
                    Err(e) => {
                        self.left.push(format!("the picture {src} ({e})"));
                        out.push(para(&none(0.0), 0.0, vec![Run { text: format!("[Picture: {}]", if alt.is_empty() { src } else { alt }), italic: true, ..Run::default() }]));
                    }
                },
                Block::Rule | Block::Page => {}
            }
        }
    }
    /// how high one piece is at this size of words
    fn high(&self, p: &Piece, size: f64, wide: f64) -> f64 {
        match p {
            Piece::Para { inn, runs, code, .. } => {
                let s = if *code { size * 0.75 } else { size };
                lines(runs, wide - inn - 8.0, s, *code) * s * 1.2 + size * 0.45
            }
            Piece::Row(t, r) => self.row(*t, r, size, wide),
            Piece::Pic(..) => 150.0,
        }
    }
    fn row(&self, t: usize, r: &[Vec<Run>], size: f64, wide: f64) -> f64 {
        let s = small(size);
        r.iter().zip(&self.tables[t].wide).map(|(c, w)| lines(c, w * wide - 14.0, s, false)).fold(1.0, f64::max) * s * 1.2 + s * 0.7
    }
    /// the pieces, parted so that each part fits on a slide, and spread evenly over as many as it takes
    fn parted(&self, l: &[Piece], size: f64, wide: f64) -> Vec<Vec<Piece>> {
        let mut best = self.cut(l, size, wide, self.room);
        let n = best.len();
        let mut room = self.room;
        while n > 1 && room > 120.0 {
            room -= 12.0;
            let p = self.cut(l, size, wide, room);
            if p.len() > n {
                break;
            }
            best = p;
        }
        best
    }
    fn cut(&self, l: &[Piece], size: f64, wide: f64, room: f64) -> Vec<Vec<Piece>> {
        let (mut out, mut cur, mut h, mut table) = (vec![], vec![], 0.0, usize::MAX);
        for p in l {
            // (a table has its head on each slide, and a little air around it)
            let head = |t: usize| self.row(t, &self.tables[t].head, size, wide) + 14.0;
            let mut need = self.high(p, size, wide);
            if let Piece::Row(t, _) = p {
                need += if *t == table { 0.0 } else { head(*t) };
            }
            if h + need > room && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                h = 0.0;
                need = self.high(p, size, wide) + if let Piece::Row(t, _) = p { head(*t) } else { 0.0 };
            }
            table = if let Piece::Row(t, _) = p { *t } else { usize::MAX };
            h += need;
            cur.push(p.clone());
        }
        out.push(cur);
        out
    }
    fn slide(&mut self, head: &[Run], l: &[&Block]) {
        self.top = if head.is_empty() { BARE } else { TOP };
        self.room = HIGH - self.top - FOOT;
        let mut all = vec![];
        self.pieces(l, &mut all, false);
        // a text that alone is longer than a slide is cut between its lines or words
        let mut cut: Vec<Piece> = vec![];
        for p in all {
            match p {
                Piece::Para { look, inn, runs, code } if self.high(&Piece::Para { look: String::new(), inn, runs: runs.clone(), code }, SMALL, WIDE - 2.0 * SIDE) > self.room => {
                    for (i, runs) in pages(&runs, code).into_iter().enumerate() {
                        cut.push(Piece::Para { look: if i == 0 { look.clone() } else { format!(" marL=\"{}\" indent=\"0\"><a:buNone/>", emu(inn)) }, inn, runs, code });
                    }
                }
                p => cut.push(p),
            }
        }
        let pics = cut.iter().filter(|p| matches!(p, Piece::Pic(..))).count();
        let rows = cut.iter().any(|p| matches!(p, Piece::Row(..)));
        // words and one picture lie side by side
        let half = (WIDE - 2.0 * SIDE - 28.0) / 2.0;
        if pics == 1 && !rows && cut.len() > 1 {
            let (pic, text): (Vec<Piece>, Vec<Piece>) = cut.iter().cloned().partition(|p| matches!(p, Piece::Pic(..)));
            if let Some(size) = SIZES.iter().find(|s| self.parted(&text, **s, half).len() == 1) {
                let left = matches!(cut[0], Piece::Pic(..));
                let (a, b) = if left { (SIDE + half + 28.0, SIDE) } else { (SIDE, SIDE + half + 28.0) };
                self.draw(head, 0, &[(text, a, half), (pic, b, half)], *size);
                return;
            }
        }
        let wide = WIDE - 2.0 * SIDE;
        let one = SIZES.iter().find(|s| self.parted(&cut, **s, wide).len() == 1).copied();
        let size = one.unwrap_or(SMALL);
        for (i, part) in self.parted(&cut, size, wide).into_iter().enumerate() {
            self.draw(head, i, &[(part, SIDE, wide)], size);
        }
    }
    /// one slide: its title (with a number if it is the second for the same), and one or two columns
    fn draw(&mut self, head: &[Run], nth: usize, cols: &[(Vec<Piece>, f64, f64)], size: f64) {
        let mut rels: Vec<(String, String, String, bool)> = vec![];
        let (mut o, mut id, mut body) = (String::new(), 2, false);
        if !head.is_empty() {
            let more = if nth > 0 { format!("<a:r><a:rPr dirty=\"0\"/><a:t> ({})</a:t></a:r>", nth + 1) } else { String::new() };
            o += &holder(id, "Title", "<p:ph type=\"title\"/>", "", &format!("<a:p>{}{more}</a:p>", self.runs(head, 0.0, false, &mut rels)));
            id += 1;
        }
        for (l, x, wide) in cols {
            let pics = l.iter().filter(|p| matches!(p, Piece::Pic(..))).count();
            let used: f64 = self.used(l, size, *wide);
            // what is left over goes to the pictures
            let each = if pics > 0 { (self.room - used) / pics as f64 } else { 0.0 };
            let (mut y, mut i) = (self.top, 0);
            while i < l.len() {
                match &l[i] {
                    Piece::Para { .. } => {
                        let (mut t, mut h) = (String::new(), 0.0);
                        while let Some(p @ Piece::Para { look, runs, code, .. }) = l.get(i) {
                            h += self.high(p, size, *wide);
                            t += &format!("<a:p><a:pPr{look}</a:pPr>{}</a:p>", self.runs(runs, if *code { size * 0.75 } else { size }, *code, &mut rels));
                            i += 1;
                        }
                        // (the last one has the rest of the room: whoever adds a line finds place for it)
                        let h = if i == l.len() { HIGH - FOOT - y } else { h };
                        o += &if body { holder(id, "Text", "", &format!("{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>", at(*x, y, *wide, h, "a")), &t) } else { holder(id, "Content", "<p:ph idx=\"1\"/>", &at(*x, y, *wide, h, "a"), &t) };
                        body = true;
                        y += h;
                    }
                    Piece::Row(t, _) => {
                        let t = *t;
                        let (tb, s) = (&self.tables[t], small(size));
                        let mut rows = vec![(true, tb.head.clone())];
                        while let Some(Piece::Row(k, r)) = l.get(i).filter(|p| matches!(p, Piece::Row(k, _) if *k == t)) {
                            let _ = k;
                            if !r.is_empty() {
                                rows.push((false, r.clone()));
                            }
                            i += 1;
                        }
                        let grid: String = tb.wide.iter().map(|w| format!("<a:gridCol w=\"{}\"/>", emu(w * wide))).collect();
                        let (mut b, mut h) = (String::new(), 0.0);
                        for (first, r) in &rows {
                            let rh = self.row(t, r, size, *wide);
                            h += rh;
                            b += &format!("<a:tr h=\"{}\">", emu(rh));
                            for c in 0..tb.wide.len() {
                                let runs: Vec<Run> = r.get(c).into_iter().flatten().map(|r| Run { bold: r.bold || *first, ..r.clone() }).collect();
                                let al = match self.tables[t].al.get(c) {
                                    Some(Al::Middle) => " algn=\"ctr\"",
                                    Some(Al::Right) => " algn=\"r\"",
                                    _ => "",
                                };
                                let no = |e: &str| format!("<a:ln{e} w=\"0\"><a:noFill/></a:ln{e}>");
                                let line = format!("<a:lnB w=\"{}\"><a:solidFill><a:schemeClr val=\"{}\"/></a:solidFill></a:lnB>", if *first { 15_875 } else { 6_350 }, if *first { "accent1" } else { "bg2" });
                                let fill = if *first { "<a:solidFill><a:schemeClr val=\"bg2\"/></a:solidFill>" } else { "<a:noFill/>" };
                                b += &format!("<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr{al}/>{}<a:endParaRPr sz=\"{}\" dirty=\"0\"/></a:p></a:txBody><a:tcPr marL=\"{m}\" marR=\"{m}\" marT=\"{n}\" marB=\"{n}\" anchor=\"ctr\">{}{}{}{line}{fill}</a:tcPr></a:tc>", self.runs(&runs, s, false, &mut rels), (s * 100.0) as i64, no("L"), no("R"), no("T"), m = emu(7.0), n = emu(s * 0.25));
                            }
                            b += "</a:tr>";
                        }
                        o += &format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Table {id}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr firstRow=\"1\"/><a:tblGrid>{grid}</a:tblGrid>{b}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>", at(*x, y + 7.0, *wide, h, "p"));
                        y += h + 14.0;
                    }
                    Piece::Pic(n, alt) => {
                        let p = match &self.pics[*n] {
                            Show::Pic(p) => p,
                            Show::Chart(c) => {
                                let (name, h) = (format!("chart{}", n + 1), (each - 10.0).min(HIGH - FOOT - y));
                                rels.push((name.clone(), "chart".into(), format!("../charts/chart{}.xml", n + 1), false));
                                o += &format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Chart {id}\" descr=\"{}\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>{}{}</p:graphicFrame>", esc(&c.alt()), at(*x, y, *wide, h, "p"), chart_at(&name));
                                (y, i, id) = (y + each, i + 1, id + 1);
                                continue;
                            }
                        };
                        let (pw, ph) = (p.wide.max(1) as f64, p.high.max(1) as f64);
                        let box_h = each - 10.0;
                        // (a small one is not blown up to more than twice its size)
                        let k = (wide / pw).min(box_h / ph).min(2.0);
                        let (w, h) = (pw * k, ph * k);
                        let name = format!("pic{n}");
                        rels.push((name.clone(), "image".into(), format!("../media/picture{}.{}", n + 1, if p.jpg { "jpg" } else { "png" }), false));
                        o += &format!("<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {id}\" descr=\"{}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{name}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>", esc(alt), at(x + (wide - w) / 2.0, if cols.len() > 1 { y + 4.0 } else { y + 5.0 + (box_h - h) / 2.0 }, w, h, "a"));
                        y += each;
                        i += 1;
                    }
                }
                id += 1;
            }
        }
        o += &self.number(id);
        self.done(o, if head.is_empty() { 4 } else if body { 2 } else { 3 }, rels);
    }
    /// what all but the pictures take
    fn used(&self, l: &[Piece], size: f64, wide: f64) -> f64 {
        let (mut h, mut t) = (0.0, usize::MAX);
        for p in l {
            match p {
                Piece::Pic(..) => {}
                Piece::Row(n, r) => {
                    h += self.row(*n, r, size, wide) + if *n == t { 0.0 } else { self.row(*n, &self.tables[*n].head, size, wide) + 14.0 };
                }
                p => h += self.high(p, size, wide),
            }
            t = if let Piece::Row(n, _) = p { *n } else { usize::MAX };
        }
        h
    }
    fn file(&mut self, title: &str, when: &str) -> Vec<u8> {
        let mut p = Parts::default();
        let n = self.slides.len();
        let ids: String = (0..n).map(|i| format!("<p:sldId id=\"{}\" r:id=\"slide{}\"/>", 256 + i, i + 1)).collect();
        p.xml("ppt/presentation.xml", &format!("{P}.presentation.main+xml"), format!("<p:presentation {NS} xmlns:r=\"{REL}\" saveSubsetFonts=\"1\"><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"master\"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>", emu(WIDE), emu(HIGH)));
        let mut r = vec![("master".to_string(), "slideMaster".to_string(), "slideMasters/slideMaster1.xml".to_string(), false), ("theme".into(), "theme".into(), "theme/theme1.xml".into(), false)];
        r.extend((1..=n).map(|i| (format!("slide{i}"), "slide".into(), format!("slides/slide{i}.xml"), false)));
        p.rels("ppt/presentation.xml", &r);
        p.xml("ppt/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml", theme());
        p.xml("ppt/slideMasters/slideMaster1.xml", &format!("{P}.slideMaster+xml"), master());
        let mut r: Vec<_> = (1..=4).map(|i| (format!("rId{i}"), "slideLayout".to_string(), format!("../slideLayouts/slideLayout{i}.xml"), false)).collect();
        r.push(("rId5".into(), "theme".into(), "../theme/theme1.xml".into(), false));
        p.rels("ppt/slideMasters/slideMaster1.xml", &r);
        for i in 1..=4 {
            let name = format!("ppt/slideLayouts/slideLayout{i}.xml");
            p.xml(&name, &format!("{P}.slideLayout+xml"), layout(i));
            p.rels(&name, &[("rId1".into(), "slideMaster".into(), "../slideMasters/slideMaster1.xml".into(), false)]);
        }
        for (i, (x, r)) in std::mem::take(&mut self.slides).into_iter().enumerate() {
            let name = format!("ppt/slides/slide{}.xml", i + 1);
            p.xml(&name, &format!("{P}.slide+xml"), x);
            p.rels(&name, &r);
        }
        for (i, x) in std::mem::take(&mut self.pics).into_iter().enumerate() {
            match x {
                Show::Pic(x) => p.raw(&format!("ppt/media/picture{}.{}", i + 1, if x.jpg { "jpg" } else { "png" }), x.bytes),
                Show::Chart(c) => p.chart("ppt", i + 1, &c, when),
            }
        }
        p.props(title, when);
        p.file("ppt/presentation.xml")
    }
}
/// the words of a table are a little smaller than those around it
fn small(size: f64) -> f64 {
    (size - 3.0).clamp(11.0, 18.0)
}
/// a long text in even parts of at most about half a slide each: code between its lines, words behind a sentence where one ends near by
fn pages(l: &[Run], code: bool) -> Vec<Vec<Run>> {
    let most = if code { 14 } else { 700 };
    let bits: Vec<(&Run, &str)> = l.iter().flat_map(|r| if code { r.text.split_inclusive('\n').collect::<Vec<_>>() } else { r.text.split_inclusive(' ').collect() }.into_iter().map(move |w| (r, w))).collect();
    let long = |w: &str| if code { 1 + w.chars().count() / 110 } else { w.chars().count() };
    let all: usize = bits.iter().map(|b| long(b.1)).sum();
    let even = all.div_ceil(all.div_ceil(most).max(1));
    let (mut out, mut cur, mut n): (Vec<Vec<Run>>, Vec<Run>, usize) = (vec![], vec![], 0);
    for (r, w) in bits {
        let ended = !code && n + 90 > even && cur.last().is_some_and(|x| x.text.trim_end().ends_with(['.', '!', '?', '\u{3002}']));
        if !cur.is_empty() && (n + long(w) > even + if code { 0 } else { 60 } || ended) {
            if let Some(x) = cur.last_mut() {
                x.text = x.text.trim_end().into();
            }
            out.push(std::mem::take(&mut cur));
            n = 0;
        }
        n += long(w);
        match cur.last_mut().filter(|x: &&mut Run| Run { text: String::new(), ..(**x).clone() } == Run { text: String::new(), ..r.clone() }) {
            Some(x) => x.text += w,
            None => cur.push(Run { text: w.into(), ..r.clone() }),
        }
    }
    out.push(cur);
    out
}

// ---------------------------------------------------------------- the design
fn tree(shapes: &str) -> String {
    format!("<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{shapes}</p:spTree>")
}
fn bar(id: usize, x: f64, y: f64) -> String {
    format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Line {id}\"/><p:cNvSpPr/><p:nvPr userDrawn=\"1\"/></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val=\"accent1\"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>", at(x, y, 44.0, 3.5, "a"))
}
fn place(id: usize, name: &str, ph: &str, xf: &str, props: &str, list: &str, text: &str) -> String {
    format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name} {id}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr><p:spPr>{xf}{}</p:spPr><p:txBody><a:bodyPr{props}<a:lstStyle>{list}</a:lstStyle>{text}</p:txBody></p:sp>", if xf.is_empty() { "" } else { "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>" })
}
const TITLE: &str = "<a:p><a:r><a:rPr/><a:t>Title</a:t></a:r></a:p>";
const NUM: &str = "<a:p><a:fld id=\"{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}\" type=\"slidenum\"><a:rPr/><a:t>#</a:t></a:fld></a:p>";
fn levels() -> String {
    ["Text", "Second level", "Third level"].iter().enumerate().map(|(i, t)| format!("<a:p><a:pPr lvl=\"{i}\"/><a:r><a:rPr/><a:t>{t}</a:t></a:r></a:p>")).collect()
}
fn master() -> String {
    let fill = |c: &str| format!("<a:solidFill><a:schemeClr val=\"{c}\"/></a:solidFill>");
    let font = |a: &str| format!("<a:latin typeface=\"+{a}-lt\"/><a:ea typeface=\"+{a}-ea\"/><a:cs typeface=\"+{a}-cs\"/>");
    let body: String = (0..9)
        .map(|i| format!("<a:lvl{}pPr marL=\"{}\" indent=\"{}\" algn=\"l\" defTabSz=\"914400\" rtl=\"0\" eaLnBrk=\"1\" latinLnBrk=\"0\" hangingPunct=\"1\"><a:lnSpc><a:spcPct val=\"100000\"/></a:lnSpc><a:spcBef><a:spcPts val=\"0\"/></a:spcBef><a:spcAft><a:spcPts val=\"800\"/></a:spcAft><a:buClr><a:schemeClr val=\"accent1\"/></a:buClr><a:buFont typeface=\"Arial\"/><a:buChar char=\"{}\"/><a:defRPr sz=\"{}\" kern=\"1200\">{}{}</a:defRPr></a:lvl{}pPr>", i + 1, emu(24.0 * (i + 1) as f64), emu(-22.0), if i % 2 == 0 { '\u{2022}' } else { '\u{2013}' }, [2200, 2000, 1800][i.min(2)], fill("tx1"), font("mn"), i + 1))
        .collect();
    let other: String = (0..9).map(|i| format!("<a:lvl{0}pPr marL=\"{1}\" algn=\"l\" defTabSz=\"914400\"><a:defRPr sz=\"1800\" kern=\"1200\">{2}{3}</a:defRPr></a:lvl{0}pPr>", i + 1, i * 457_200, fill("tx1"), font("mn"))).collect();
    let shapes = place(2, "Title", "type=\"title\"", &at(SIDE, 30.0, WIDE - 2.0 * SIDE, 62.0, "a"), " lIns=\"0\" rIns=\"0\" anchor=\"b\"><a:normAutofit/></a:bodyPr>", "", TITLE)
        + &place(3, "Text", "type=\"body\" idx=\"1\"", &at(SIDE, TOP, WIDE - 2.0 * SIDE, ROOM, "a"), " lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:normAutofit/></a:bodyPr>", "", &levels())
        + &place(4, "Slide Number", "type=\"sldNum\" sz=\"quarter\" idx=\"4\"", &at(WIDE - SIDE - 80.0, HIGH - 36.0, 80.0, 20.0, "a"), " rIns=\"0\" anchor=\"ctr\"/>", &format!("<a:lvl1pPr algn=\"r\"><a:defRPr sz=\"1100\">{}</a:defRPr></a:lvl1pPr>", fill("accent6")), NUM);
    format!(
        "<p:sldMaster {NS} xmlns:r=\"{REL}\"><p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg>{}</p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/><p:sldLayoutId id=\"2147483650\" r:id=\"rId2\"/><p:sldLayoutId id=\"2147483651\" r:id=\"rId3\"/><p:sldLayoutId id=\"2147483652\" r:id=\"rId4\"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn=\"l\" defTabSz=\"914400\"><a:lnSpc><a:spcPct val=\"90000\"/></a:lnSpc><a:spcBef><a:spcPct val=\"0\"/></a:spcBef><a:buNone/><a:defRPr sz=\"3000\" b=\"1\" kern=\"1200\">{}{}</a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle>{body}</p:bodyStyle><p:otherStyle>{other}</p:otherStyle></p:txStyles></p:sldMaster>",
        tree(&shapes),
        fill("tx2"),
        font("mj")
    )
}
/// 1: the opening one, 2: title and text, 3: title alone, 4: no title
fn layout(n: usize) -> String {
    let num = |id: usize| place(id, "Slide Number", "type=\"sldNum\" sz=\"quarter\" idx=\"12\"", "", "/>", "", NUM);
    let (kind, name, shapes) = match n {
        1 => (
            "title",
            "Title Slide",
            place(2, "Title", "type=\"ctrTitle\"", &at(84.0, 130.0, WIDE - 168.0, 140.0, "a"), " anchor=\"b\"><a:normAutofit/></a:bodyPr>", "<a:lvl1pPr><a:defRPr sz=\"4800\" b=\"1\"/></a:lvl1pPr>", TITLE)
                + &bar(4, 84.0, 284.0)
                + &place(3, "Subtitle", "type=\"subTitle\" idx=\"1\"", &at(84.0, 302.0, WIDE - 168.0, 110.0, "a"), "><a:normAutofit/></a:bodyPr>", "<a:lvl1pPr marL=\"0\" indent=\"0\"><a:buNone/><a:defRPr sz=\"2200\"><a:solidFill><a:schemeClr val=\"accent6\"/></a:solidFill></a:defRPr></a:lvl1pPr>", "<a:p><a:r><a:rPr/><a:t>Subtitle</a:t></a:r></a:p>"),
        ),
        2 => ("obj", "Title and Content", place(2, "Title", "type=\"title\"", "", "/>", "", TITLE) + &bar(5, SIDE, 98.0) + &place(3, "Content", "idx=\"1\"", "", "/>", "", &levels()) + &num(4)),
        4 => ("obj", "Content without Title", place(2, "Content", "idx=\"1\"", &at(SIDE, BARE, WIDE - 2.0 * SIDE, HIGH - BARE - FOOT, "a"), "/>", "", &levels()) + &num(3)),
        _ => ("titleOnly", "Title Only", place(2, "Title", "type=\"title\"", "", "/>", "", TITLE) + &bar(4, SIDE, 98.0) + &num(3)),
    };
    format!("<p:sldLayout {NS} xmlns:r=\"{REL}\" type=\"{kind}\" preserve=\"1\"><p:cSld name=\"{name}\">{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>", tree(&shapes))
}
fn theme() -> String {
    let c: String = [("dk1", "1B2233"), ("lt1", "FFFFFF"), ("dk2", "1F2A44"), ("lt2", "EEF1F6"), ("accent1", "2F5FD0"), ("accent2", "E8743B"), ("accent3", "2A9D8F"), ("accent4", "8A5CD1"), ("accent5", "E0A526"), ("accent6", "5B6B84"), ("hlink", "1F5FC4"), ("folHlink", "6B4FA0")].iter().map(|(n, v)| format!("<a:{n}><a:srgbClr val=\"{v}\"/></a:{n}>")).collect();
    let f = "<a:latin typeface=\"Calibri\"/><a:ea typeface=\"Yu Gothic\"/><a:cs typeface=\"\"/>";
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"9525\">{fill}</a:ln>");
    let none = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!("<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Plain\"><a:themeElements><a:clrScheme name=\"Plain\">{c}</a:clrScheme><a:fontScheme name=\"Plain\"><a:majorFont>{f}</a:majorFont><a:minorFont>{f}</a:minorFont></a:fontScheme><a:fmtScheme name=\"Plain\"><a:fillStyleLst>{0}</a:fillStyleLst><a:lnStyleLst>{1}</a:lnStyleLst><a:effectStyleLst>{2}</a:effectStyleLst><a:bgFillStyleLst>{0}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>", fill.repeat(3), line.repeat(3), none.repeat(3))
}

#[cfg(test)]
mod tests {
    use super::super::md::blocks;
    use super::*;
    /// the deck before it is a file: where each thing on each slide ends, in points
    fn ends(t: &str) -> (usize, Vec<f64>) {
        let l = blocks(t);
        let mut pic = |_: &str| Ok(Pic { bytes: vec![1], jpg: false, wide: 1280, high: 800 });
        let (f, n, left) = make(&l, "", "2026-12-25T21:00:00Z", &mut pic);
        assert!(f.starts_with(b"PK") && left.is_empty());
        let mut d = Deck { slides: vec![], pics: vec![], tables: vec![], picture: &mut pic, left: vec![], top: TOP, room: ROOM };
        let refs: Vec<&Block> = l.iter().filter(|b| !matches!(b, Block::Head(..))).collect();
        d.slide(&[Run { text: "T".into(), ..Run::default() }], &refs);
        let num = |s: &str, k: &str| s.split_once(k).and_then(|x| x.1.split('"').next()).and_then(|x| x.parse::<f64>().ok()).unwrap() / 12700.0;
        let ends = d.slides.iter().flat_map(|s| s.0.split("<a:off ").skip(1).map(|x| num(x, " y=\"").max(num(x, "y=\"")) + num(x, "cy=\"")).collect::<Vec<_>>()).collect();
        (n, ends)
    }
    #[test]
    fn nothing_goes_over_the_edge() {
        let row = |n: usize| (0..n).map(|i| format!("| Item {i} | {} |\n", "word ".repeat(i % 9 + 1))).collect::<String>();
        let long = "A sentence that goes on for a while, as they do. ".repeat(80);
        for (t, more) in [
            ("## T\n\n- a\n- b".to_string(), false),
            (format!("## T\n\n{long}"), true),
            (format!("## T\n\n{}", "- a point with some words in it\n".repeat(60)), true),
            (format!("## T\n\n| A | B |\n|---|---|\n{}", row(60)), true),
            (format!("## T\n\ntext\n\n| A | B |\n|---|---|\n{}\n![p](a.png)\n\n![q](b.png)", row(5)), true),
            ("## T\n\ntext\n\n![p](a.png)\n\n![q](b.png)".to_string(), false),
            (format!("## T\n\n```\n{}```", "let a = 1;\n".repeat(90)), true),
            ("## T\n\n- one\n\n![p](a.png)".to_string(), false),
        ] {
            let (n, e) = ends(&t);
            assert!((n > 1) == more && e.iter().all(|e| *e <= HIGH - FOOT + 1.0), "{} slides, {:?} for {}", n, e.iter().copied().fold(0.0, f64::max), &t[..40.min(t.len())]);
        }
    }
    #[test]
    fn what_begins_a_slide() {
        let n = |t: &str| ends(t).0;
        assert_eq!((n("# A\n\nx\n\n## B\n\ny"), n("# A\n\n---\n\n## B\n\n---\n\nc"), n("# A\n### B\nx\n### C\ny\n### D\nz"), n("## A\n### b\nx\n### c\ny")), (2, 3, 4, 1));
    }
}
