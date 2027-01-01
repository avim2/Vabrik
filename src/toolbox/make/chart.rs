// Charts. A model writes one as a block of code called "chart": its kind and title, then a table (names on the left, a column for each
// row of bars or each line). In Word, Excel and PowerPoint it is a real chart that can be changed there, with its numbers; on a page for
// printing it is drawn here.
use super::md::{Al, Block, blocks, words};
use super::office::{REL, esc};
use super::sums::{self, Book, Cell, Sheet, Val, column};
use super::xlsx::{self, number_in};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// upright bars
    Bar,
    /// bars that lie: for long names
    Flat,
    Line,
    Pie,
}
#[derive(Clone, Debug)]
pub struct Chart {
    pub kind: Kind,
    pub title: String,
    /// what is counted: the head of each column of numbers
    pub names: Vec<String>,
    /// what it is counted for: the first column
    pub cats: Vec<String>,
    /// for each name a number for each of cats
    pub vals: Vec<Vec<Option<f64>>>,
    /// how Excel shows these numbers
    pub form: String,
    /// the table as it was written
    pub rows: Vec<Vec<(String, bool)>>,
}
/// eight colours that also people who see fewer colours tell apart when they stand side by side in this order; more than eight nobody can
const INKS: [&str; 8] = ["257DE0", "F47230", "00B894", "F2A600", "EE7FAC", "008A17", "6A4CE2", "EC4647"];
const DARK: &str = "191919";
const GREY: &str = "666666";
const GRID: &str = "E7E7E7";
const CATS: usize = 200;

/// is this block of code a chart?
pub fn is(lang: &str) -> bool {
    lang.trim().split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("chart"))
}
/// `lang` is what stands behind the fence ("chart", or "chart bar Costs"), `t` the text
pub fn read(lang: &str, t: &str) -> Result<(Chart, Vec<String>), String> {
    let mut told = vec![];
    let head: String = lang.trim().split_once(char::is_whitespace).map_or(String::new(), |x| x.1.trim().to_string());
    let lines: Vec<&str> = t.lines().collect();
    let at = lines.iter().position(|l| l.trim_start().starts_with('|')).ok_or("there is no table in it (| Month | Costs |)")?;
    let head = std::iter::once(head.as_str()).chain(lines[..at].iter().map(|l| l.trim())).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    let (word, rest) = head.split_once(|c: char| c.is_whitespace() || c == ':').unwrap_or((&head, ""));
    let mut kind = match word.trim_end_matches(':').to_lowercase().as_str() {
        "bar" | "bars" | "column" | "columns" | "barchart" => Some(Kind::Bar),
        "line" | "lines" | "area" => Some(Kind::Line),
        "pie" | "donut" | "doughnut" => Some(Kind::Pie),
        _ => None,
    };
    // (without a kind all of it is the title, and bars are right for most)
    let title = if kind.is_some() { rest } else { &head }.trim_matches(|c: char| c.is_whitespace() || c == ':' || c == '"').to_string();
    let Some(Block::Table(_, rows)) = blocks(&lines[at..].join("\n")).into_iter().next() else { return Err("its table cannot be read: it needs a head, a line |---|---| and rows".into()) };
    let rows: Vec<Vec<(String, bool)>> = rows.iter().map(|r| r.iter().map(|c| (words(c).replace('\n', " ").trim().to_string(), false)).collect()).collect();
    let n = rows[0].len();
    if n < 2 || rows.len() < 2 {
        return Err("its table needs names on the left and at least one column of numbers".into());
    }
    if rows.len() - 1 > CATS || n - 1 > INKS.len() {
        return Err(format!("it has {} rows and {} columns of numbers, and nobody can read a chart with more than {CATS} and {}", rows.len() - 1, n - 1, INKS.len()));
    }
    let mut form = String::new();
    let point = super::xlsx::point_of(rows[1..].iter().flat_map(|r| &r[1..]).map(|c| c.0.as_str()));
    let vals: Vec<Vec<Option<f64>>> = (1..n)
        .map(|c| {
            rows[1..].iter().map(|r| {
                let (v, f) = r.get(c).and_then(|x| number_in(&x.0, point))?;
                if f.len() > form.len() {
                    form = f;
                }
                Some(v)
            }).collect()
        })
        .collect();
    let cats: Vec<String> = rows[1..].iter().map(|r| r[0].0.clone()).collect();
    let sums = rows[1..].iter().flat_map(|r| &r[1..]).filter(|c| c.0.starts_with('=')).count();
    let odd: Vec<&str> = rows[1..].iter().flat_map(|r| &r[1..]).map(|c| c.0.as_str()).filter(|c| !c.is_empty() && !c.starts_with('=') && number_in(c, point).is_none()).collect();
    if vals.iter().flatten().all(Option::is_none) && sums == 0 {
        return Err("there are no numbers in its table (a cell has 12, not 12 kg: what it is counted in stands in the head)".into());
    }
    if let Some(o) = odd.first() {
        told.push(format!("\"{o}\"{} in the chart {title} is no number and is left out there", if odd.len() > 1 { format!(" and {} more", odd.len() - 1) } else { String::new() }));
    }
    let mut c = Chart { kind: kind.take().unwrap_or(Kind::Bar), title, names: rows[0][1..].iter().map(|c| c.0.clone()).collect(), cats, vals, form, rows };
    if c.kind == Kind::Pie && (c.names.len() > 1 || c.cats.len() > 6 || c.vals[0].iter().flatten().any(|v| *v < 0.0)) {
        told.push(format!("the chart {} has bars: a pie shows one column of at most 6 parts, none below zero", c.title));
        c.kind = Kind::Bar;
    }
    let long = c.cats.iter().map(|c| c.chars().count()).max().unwrap_or(0);
    if c.kind == Kind::Bar && c.cats.len() <= 24 && (long > 16 || long * c.cats.len() > 96) {
        c.kind = Kind::Flat;
    }
    Ok((c, told))
}

/// the same for a file without sheets: formulas in its table are worked out from this table alone
pub fn alone(lang: &str, t: &str) -> Result<(Chart, Vec<String>), String> {
    let (mut c, mut told) = read(lang, t)?;
    if c.rows[1..].iter().flat_map(|r| &r[1..]).any(|x| x.0.starts_with('=')) {
        let point = super::xlsx::point_of(c.rows[1..].iter().flat_map(|r| &r[1..]).map(|c| c.0.as_str()));
        let cell = |s: &str| match s.strip_prefix('=').map(sums::read) {
            Some(Ok(t)) => Cell::Sum(t),
            _ => Cell::Is(number_in(s, point).map_or_else(|| Val::Text(s.into()), |x| Val::Num(x.0))),
        };
        let sheets = [Sheet { name: "Data".into(), rows: c.rows.iter().map(|r| r.iter().map(|x| if x.0.is_empty() { Cell::Is(Val::Empty) } else { cell(&x.0) }).collect()).collect() }];
        let book = Book::new(&sheets, &|| false);
        c.fill(|r, col| book.at(0, r, col, 0));
        let open = c.vals.iter().enumerate().flat_map(|(s, l)| l.iter().enumerate().filter(|v| v.1.is_none()).map(move |(i, _)| (i + 1, s + 1))).find(|(r, s)| c.rows[*r].get(*s).is_some_and(|x| x.0.starts_with('=')));
        if let Some((r, s)) = open {
            told.push(format!("{} in the chart {} could not be worked out and is left out there", c.rows[r][s].0, c.title));
        }
    }
    Ok((c, told))
}
/// what is said of one that cannot be drawn
/// the text of a chart that could not be drawn, to stand there instead. A chart in it is not tried again: they could lie in each other
/// by the thousand
pub fn text(t: &str) -> Vec<Block> {
    fn plain(l: &mut [Block]) {
        for b in l {
            match b {
                Block::Code(lang, _) if is(lang) => lang.clear(),
                Block::Quote(q) => plain(q),
                _ => {}
            }
        }
    }
    let mut l = super::md::blocks(t);
    plain(&mut l);
    l
}
pub fn not(t: &str, why: &str) -> String {
    let first: String = t.lines().next().unwrap_or("").trim().chars().take(60).collect();
    format!("the chart \"{first}\" could not be drawn: {why}. Its text is there instead")
}

impl Chart {
    /// how high it is best, in points, where it is about 460 wide
    pub fn high(&self) -> f64 {
        if self.kind == Kind::Flat { (70.0 + self.cats.len() as f64 * (10.0 + 15.0 * self.names.len() as f64)).clamp(160.0, 620.0) } else { 250.0 }
    }
    /// the small Excel file that lies in a Word or PowerPoint file, so that the numbers can be changed there
    pub fn book(&self, when: &str) -> Vec<u8> {
        xlsx::make(vec![xlsx::Table { name: "Data".into(), al: vec![Al::Left; self.names.len() + 1], rows: self.rows.clone(), chart: None }], "", when, &|| false).map(|m| m.file).unwrap_or_default()
    }
    /// what somebody hears who cannot see it
    pub fn alt(&self) -> String {
        let k = match self.kind {
            Kind::Line => "Line chart",
            Kind::Pie => "Pie chart",
            _ => "Bar chart",
        };
        format!("{k}: {}{} for {}", if self.title.is_empty() { String::new() } else { format!("{}. ", self.title) }, self.names.join(", "), self.cats.iter().take(12).cloned().collect::<Vec<_>>().join(", "))
    }
    fn labels(&self) -> bool {
        self.names.len() == 1 && self.cats.len() <= 12 && self.kind != Kind::Line
    }
    /// what a program calls the value in cell `v`, filled in from a book that has worked it out
    pub fn fill(&mut self, of: impl Fn(usize, usize) -> Option<Val>) {
        for (s, l) in self.vals.iter_mut().enumerate() {
            for (i, v) in l.iter_mut().enumerate() {
                if v.is_none() && let Some(Val::Num(x)) = of(i + 1, s + 1) {
                    *v = Some(x);
                }
            }
        }
    }
    /// the part of an Office file that is the chart. Its numbers come from this sheet; `inside`: that sheet lies in a file beside it (rId1).
    /// `size`: of its words, in hundredths of a point
    pub fn xml(&self, sheet: &str, inside: bool, size: usize) -> String {
        let sheet = format!("'{}'", sheet.replace('\'', "''"));
        let fill = |c: &str| format!("<a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill>");
        let look = |size: usize, c: &str, bold: bool| format!("<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"{size}\" b=\"{}\">{}</a:defRPr></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>", bold as u8, fill(c));
        let n = self.cats.len();
        let form = if self.form.is_empty() { "General" } else { &self.form };
        let strs = |f: String, l: &[String]| format!("<c:strRef><c:f>{}</c:f><c:strCache><c:ptCount val=\"{}\"/>{}</c:strCache></c:strRef>", esc(&f), l.len(), l.iter().enumerate().map(|(i, t)| format!("<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(t))).collect::<String>());
        let mut all = String::new();
        for (i, (name, l)) in self.names.iter().zip(&self.vals).enumerate() {
            let (col, ink) = (column(i + 1), INKS[i]);
            let looks = match self.kind {
                Kind::Line => format!("<c:spPr><a:ln w=\"28575\" cap=\"rnd\">{}<a:round/></a:ln></c:spPr><c:marker><c:symbol val=\"{}\"/>{}</c:marker>", fill(ink), if n <= 24 { "circle" } else { "none" }, if n <= 24 { format!("<c:size val=\"6\"/><c:spPr>{}<a:ln w=\"9525\">{}</a:ln></c:spPr>", fill(ink), fill("FFFFFF")) } else { String::new() }),
                Kind::Pie => (0..n).map(|p| format!("<c:dPt><c:idx val=\"{p}\"/><c:bubble3D val=\"0\"/><c:spPr>{}<a:ln w=\"19050\">{}</a:ln></c:spPr></c:dPt>", fill(INKS[p]), fill("FFFFFF"))).collect(),
                _ => format!("<c:spPr>{}</c:spPr><c:invertIfNegative val=\"0\"/>", fill(ink)),
            };
            let show = |val: u8, part: u8, at: &str, form: &str| format!("<c:dLbls><c:numFmt formatCode=\"{}\" sourceLinked=\"0\"/><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>{}<c:dLblPos val=\"{at}\"/><c:showLegendKey val=\"0\"/><c:showVal val=\"{val}\"/><c:showCatName val=\"0\"/><c:showSerName val=\"0\"/><c:showPercent val=\"{part}\"/><c:showBubbleSize val=\"0\"/></c:dLbls>", esc(form), look(size, DARK, false));
            let labels = if self.kind == Kind::Pie { show(0, 1, "outEnd", "0%") } else if self.labels() { show(1, 0, "outEnd", form) } else { String::new() };
            let pts: String = l.iter().enumerate().filter_map(|(i, v)| v.map(|v| format!("<c:pt idx=\"{i}\"><c:v>{v}</c:v></c:pt>"))).collect();
            all += &format!(
                "<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/><c:tx>{}</c:tx>{looks}{labels}<c:cat>{}</c:cat><c:val><c:numRef><c:f>{}</c:f><c:numCache><c:formatCode>{}</c:formatCode><c:ptCount val=\"{n}\"/>{pts}</c:numCache></c:numRef></c:val>{}</c:ser>",
                strs(format!("{sheet}!${col}$1"), std::slice::from_ref(name)),
                strs(format!("{sheet}!$A$2:$A${}", n + 1), &self.cats),
                esc(&format!("{sheet}!${col}$2:${col}${}", n + 1)),
                esc(form),
                if self.kind == Kind::Line { "<c:smooth val=\"0\"/>" } else { "" },
            );
        }
        let ids = "<c:axId val=\"111\"/><c:axId val=\"222\"/>";
        let flat = self.kind == Kind::Flat;
        let plot = match self.kind {
            Kind::Pie => format!("<c:pieChart><c:varyColors val=\"1\"/>{all}<c:firstSliceAng val=\"0\"/></c:pieChart>"),
            Kind::Line => format!("<c:lineChart><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>{all}<c:marker val=\"1\"/>{ids}</c:lineChart>"),
            _ => format!("<c:barChart><c:barDir val=\"{}\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>{all}<c:gapWidth val=\"70\"/><c:overlap val=\"-6\"/>{ids}</c:barChart>", if flat { "bar" } else { "col" }),
        };
        // (bars begin at zero, or their lengths lie; what lies is read from the top)
        let zero = self.kind != Kind::Line && self.vals.iter().flatten().flatten().all(|v| *v >= 0.0);
        // (the lines behind it stand at whole numbers when all of it is large: "300", not "300.00")
        let have = || self.vals.iter().flatten().flatten().copied();
        let far = have().fold(0.0, f64::max) - have().fold(0.0, f64::min);
        let whole = match form.split_once('.') {
            Some((a, b)) if far >= if form.contains('%') { 0.1 } else { 10.0 } => format!("{a}{}", b.trim_start_matches('0')),
            _ => form.to_string(),
        };
        let axes = if self.kind == Kind::Pie { String::new() } else {
            format!(
                "<c:catAx><c:axId val=\"111\"/><c:scaling><c:orientation val=\"{}\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{}\"/><c:numFmt formatCode=\"General\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"low\"/><c:spPr><a:ln w=\"9525\">{}</a:ln></c:spPr>{t}<c:crossAx val=\"222\"/><c:crosses val=\"autoZero\"/><c:auto val=\"0\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/></c:catAx><c:valAx><c:axId val=\"222\"/><c:scaling><c:orientation val=\"minMax\"/>{}</c:scaling><c:delete val=\"0\"/><c:axPos val=\"{}\"/><c:majorGridlines><c:spPr><a:ln w=\"6350\">{}</a:ln></c:spPr></c:majorGridlines><c:numFmt formatCode=\"{}\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr>{t}<c:crossAx val=\"111\"/><c:crosses val=\"{}\"/><c:crossBetween val=\"between\"/></c:valAx>",
                if flat { "maxMin" } else { "minMax" }, if flat { "l" } else { "b" }, fill("BFBFBF"), if zero { "<c:min val=\"0\"/>" } else { "" }, if flat { "b" } else { "l" }, fill(GRID), esc(&whole), if flat { "max" } else { "autoZero" },
                t = look(size, GREY, false)
            )
        };
        let title = if self.title.is_empty() { "<c:autoTitleDeleted val=\"1\"/>".to_string() } else {
            format!("<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"{2}\" b=\"1\">{0}</a:defRPr></a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"{2}\" b=\"1\">{0}</a:rPr><a:t>{1}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/>", fill(DARK), esc(&self.title), size * 13 / 10)
        };
        let legend = if self.names.len() > 1 || self.kind == Kind::Pie { format!("<c:legend><c:legendPos val=\"{}\"/><c:overlay val=\"0\"/>{}</c:legend>", if self.kind == Kind::Pie { "r" } else { "b" }, look(size, GREY, false)) } else { String::new() };
        format!(
            "<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{REL}\"><c:date1904 val=\"0\"/><c:roundedCorners val=\"0\"/><c:chart>{title}<c:plotArea><c:layout/>{plot}{axes}</c:plotArea>{legend}<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:spPr>{}<a:ln><a:noFill/></a:ln></c:spPr>{}</c:chartSpace>",
            fill("FFFFFF"),
            if inside { "<c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/></c:externalData>" } else { "" }
        )
    }

    /// the chart as a drawing, for a page that is printed
    pub fn svg(&self) -> String {
        let (w, top) = (640.0, if self.title.is_empty() { 14.0 } else { 40.0 });
        let text = |x: f64, y: f64, at: &str, c: &str, more: &str, t: &str| format!("<text x=\"{x:.1}\" y=\"{y:.1}\" text-anchor=\"{at}\" fill=\"#{c}\"{more}>{}</text>", esc(t));
        // (letters are about half as wide as high; those of East Asia as wide as high)
        let long = |t: &str| t.chars().map(|c| if (c as u32) > 0x2e80 { 11.5 } else { 6.0 }).sum::<f64>();
        let mut o = if self.title.is_empty() { String::new() } else { text(0.0, 17.0, "start", DARK, " font-size=\"14\" font-weight=\"700\"", &self.title) };
        let have: Vec<f64> = self.vals.iter().flatten().flatten().copied().collect();
        let mut high;
        // the names of the rows of bars or lines, below or (a pie) beside it
        let keys = |l: &[String], x0: f64, y0: f64, down: bool| {
            let (mut x, mut y, mut o) = (x0, y0, String::new());
            for (i, n) in l.iter().enumerate() {
                if !down && x > x0 && x + long(n) + 34.0 > w {
                    (x, y) = (x0, y + 18.0);
                }
                o += &format!("<rect x=\"{x:.1}\" y=\"{:.1}\" width=\"10\" height=\"10\" rx=\"2\" fill=\"#{}\"/>{}", y - 9.0, INKS[i], text(x + 15.0, y, "start", GREY, "", n));
                if down { y += 20.0 } else { x += long(n) + 34.0 }
            }
            (o, y)
        };
        if self.kind == Kind::Pie {
            let sum: f64 = have.iter().filter(|v| **v > 0.0).sum();
            let (cx, cy, r) = (190.0, top + 122.0, 108.0);
            high = cy + r + 12.0;
            let mut a = 0.0f64;
            for (i, v) in self.vals[0].iter().enumerate() {
                let part = v.unwrap_or(0.0).max(0.0) / if sum > 0.0 { sum } else { 1.0 };
                let b = a + part * std::f64::consts::TAU;
                let p = |t: f64, r: f64| (cx + r * t.sin(), cy - r * t.cos());
                let ((x1, y1), (x2, y2), (tx, ty)) = (p(a, r), p(b, r), p((a + b) / 2.0, r + 16.0));
                o += &if part > 0.9999 { format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"#{}\"/>", INKS[i]) } else if part > 0.0 { format!("<path d=\"M{cx} {cy}L{x1:.2} {y1:.2}A{r} {r} 0 {} 1 {x2:.2} {y2:.2}Z\" fill=\"#{}\" stroke=\"#fff\" stroke-width=\"2\"/>", (part > 0.5) as u8, INKS[i]) } else { String::new() };
                if part >= 0.03 {
                    o += &text(tx, ty + 4.0, "middle", DARK, "", &format!("{:.0}%", part * 100.0));
                }
                a = b;
            }
            o += &keys(&self.cats, 370.0, cy - self.cats.len() as f64 * 10.0 + 14.0, true).0;
        } else {
            let (mut lo, mut hi) = have.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            if have.is_empty() {
                (lo, hi) = (0.0, 1.0);
            }
            // (a line may begin above zero where all of it lies far above; bars never)
            if self.kind != Kind::Line || lo < 0.0 || lo < (hi - lo) * 1.5 {
                (lo, hi) = (lo.min(0.0), hi.max(0.0));
            }
            if hi - lo < 1e-12 {
                hi = lo + 1.0;
            }
            let step = nice((hi - lo) / 5.0);
            let (lo, hi) = ((lo / step + 1e-9).floor() * step, (hi / step - 1e-9).ceil() * step);
            let n = ((hi - lo) / step).round() as usize;
            let tick = |i: usize| said(lo + step * i as f64, &self.form, Some(step));
            let (cats, series) = (self.cats.len() as f64, self.names.len() as f64);
            if self.kind == Kind::Flat {
                let left = self.cats.iter().map(|c| long(c)).fold(30.0, f64::max).min(230.0) + 10.0;
                let right = w - self.cats.iter().enumerate().filter_map(|(i, _)| self.vals[0][i]).map(|v| long(&said(v, &self.form, None))).fold(0.0, f64::max) - 8.0;
                let thick = (52.0 / series).clamp(7.0, 20.0);
                let band = thick * series + 2.0 * (series - 1.0) + 12.0;
                let bottom = top + band * cats;
                let x = |v: f64| left + (v - lo) / (hi - lo) * (right - left);
                for i in 0..=n {
                    let at = x(lo + step * i as f64);
                    o += &format!("<path d=\"M{at:.1} {top:.1}V{bottom:.1}\" stroke=\"#{GRID}\"/>{}", text(at, bottom + 16.0, "middle", GREY, "", &tick(i)));
                }
                for (i, c) in self.cats.iter().enumerate() {
                    let y0 = top + band * i as f64 + 6.0;
                    // (a name that is too long ends in dots)
                    let mut t: String = c.chars().take(200).collect();
                    while long(&t) > 232.0 {
                        t.pop();
                    }
                    if t.len() < c.len() {
                        t = format!("{}\u{2026}", t.trim_end());
                    }
                    o += &text(left - 8.0, y0 + (band - 12.0) / 2.0 + 4.0, "end", GREY, "", &t);
                    for (s, l) in self.vals.iter().enumerate() {
                        let Some(v) = l[i] else { continue };
                        let y = y0 + s as f64 * (thick + 2.0);
                        o += &bar(x(0.0), x(v), y, thick, true, INKS[s]);
                        if self.labels() {
                            o += &text(x(v.max(0.0)) + 5.0, y + thick / 2.0 + 4.0, "start", DARK, "", &said(v, &self.form, None));
                        }
                    }
                }
                o += &format!("<path d=\"M{0:.1} {top:.1}V{bottom:.1}\" stroke=\"#bfbfbf\"/>", x(0.0));
                high = bottom + 24.0;
            } else {
                let left = (0..=n).map(|i| long(&tick(i))).fold(0.0, f64::max) + 10.0;
                let bottom = top + 220.0;
                let y = |v: f64| bottom - (v - lo) / (hi - lo) * (bottom - top - 8.0);
                for i in 0..=n {
                    let at = y(lo + step * i as f64);
                    o += &format!("<path d=\"M{left:.1} {at:.1}H{w}\" stroke=\"#{GRID}\"/>{}", text(left - 7.0, at + 4.0, "end", GREY, "", &tick(i)));
                }
                let band = (w - left) / cats;
                let mid = |i: usize| left + band * (i as f64 + 0.5);
                // (as many names as there is room for)
                let every = (self.cats.iter().map(|c| long(c)).fold(0.0, f64::max) + 8.0) / band;
                for (i, c) in self.cats.iter().enumerate().step_by((every.ceil() as usize).max(1)) {
                    o += &text(mid(i), bottom + 17.0, "middle", GREY, "", c);
                }
                for (s, l) in self.vals.iter().enumerate() {
                    if self.kind == Kind::Line {
                        // (where a number is missing the line has a gap)
                        let (mut d, mut dots, mut on) = (String::new(), String::new(), false);
                        for (i, v) in l.iter().enumerate() {
                            let Some(v) = v else {
                                on = false;
                                continue;
                            };
                            d += &format!("{}{:.1} {:.1}", if on { "L" } else { "M" }, mid(i), y(*v));
                            on = true;
                            if cats <= 24.0 {
                                dots += &format!("<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"4\" fill=\"#{}\" stroke=\"#fff\" stroke-width=\"1.5\"/>", mid(i), y(*v), INKS[s]);
                            }
                        }
                        o += &format!("<path d=\"{d}\" fill=\"none\" stroke=\"#{}\" stroke-width=\"2\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>{dots}", INKS[s]);
                        continue;
                    }
                    let thick = ((band * 0.72 - 2.0 * (series - 1.0)) / series).clamp(1.5, 34.0);
                    let all = thick * series + 2.0 * (series - 1.0);
                    for (i, v) in l.iter().enumerate() {
                        let Some(v) = v else { continue };
                        let x = mid(i) - all / 2.0 + s as f64 * (thick + 2.0);
                        o += &bar(y(0.0), y(*v), x, thick, false, INKS[s]);
                        let t = said(*v, &self.form, None);
                        if self.labels() && long(&t) < band {
                            o += &text(x + thick / 2.0, if *v < 0.0 { y(*v) + 13.0 } else { y(*v) - 5.0 }, "middle", DARK, "", &t);
                        }
                    }
                }
                o += &format!("<path d=\"M{left:.1} {0:.1}H{w}\" stroke=\"#bfbfbf\"/>", y(0.0f64.clamp(lo, hi)));
                high = bottom + 26.0;
            }
            if self.names.len() > 1 {
                let (k, y) = keys(&self.names, 0.0, high + 12.0, false);
                o += &k;
                high = y + 8.0;
            }
        }
        format!("<svg viewBox=\"0 0 {w} {high:.0}\" width=\"100%\" font-size=\"11.5\" role=\"img\" aria-label=\"{}\">{o}</svg>", esc(&self.alt()))
    }
}
/// a bar from the line of zero to its end, that end a little round
fn bar(from: f64, to: f64, side: f64, thick: f64, flat: bool, ink: &str) -> String {
    let len = (to - from).abs();
    let r = 4.0f64.min(len).min(thick / 2.0);
    let s = if to > from { 1.0 } else { -1.0 };
    let (a, b) = (side, side + thick);
    let p = |along: f64, across: f64| if flat { format!("{along:.1} {across:.1}") } else { format!("{across:.1} {along:.1}") };
    if len < 0.05 {
        return String::new();
    }
    format!("<path d=\"M{}L{}Q{} {}L{}Q{} {}L{}Z\" fill=\"#{ink}\"/>", p(from, a), p(to - s * r, a), p(to, a), p(to, a + r), p(to, b - r), p(to, b), p(to - s * r, b), p(from, b))
}
/// the next larger of 1, 2, 2.5, 5, 10 times a power of ten
fn nice(x: f64) -> f64 {
    let p = 10f64.powf(x.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|n| n * p).find(|n| *n >= x * 0.999_999).unwrap_or(p * 10.0)
}
/// a number as Excel shows it with this form: the signs around it, its dots and commas. `step`: only as many digits as such steps need
fn said(x: f64, form: &str, step: Option<f64>) -> String {
    let form = form.split(';').next().unwrap_or("");
    let part = form.contains('%');
    let k = if part { 100.0 } else { 1.0 };
    let digits = match step {
        Some(s) => (0..6).find(|d| ((s * k * 10f64.powi(*d)).round() - s * k * 10f64.powi(*d)).abs() < 1e-6).unwrap_or(6) as usize,
        None if form.is_empty() => (0..6).find(|d| ((x * 10f64.powi(*d)).round() - x * 10f64.powi(*d)).abs() < 1e-6).unwrap_or(6) as usize,
        None => form.split_once('.').map_or(0, |f| f.1.chars().take_while(|c| *c == '0').count()),
    };
    let t = format!("{:.digits$}", (x * k).abs());
    let (whole, rest) = t.split_once('.').map_or((t.as_str(), String::new()), |(a, b)| (a, format!(".{b}")));
    let whole: String = if form.contains("#,##") || form.is_empty() && whole.len() > 4 { whole.chars().enumerate().flat_map(|(i, c)| if i > 0 && (whole.len() - i) % 3 == 0 { vec![',', c] } else { vec![c] }).collect() } else { whole.into() };
    // what stands before and behind the digits: in quotes or behind a backslash
    let (mut before, mut behind, mut seen, mut quoted, mut next) = (String::new(), String::new(), false, false, false);
    for c in form.chars() {
        match c {
            '"' if !next => quoted = !quoted,
            '\\' if !quoted && !next => next = true,
            '#' | '0' | ',' | '.' if !quoted && !next => seen = true,
            c => {
                if seen { &mut behind } else { &mut before }.push(c);
                next = false;
            }
        }
    }
    let minus = if x < 0.0 && t.bytes().any(|b| (b'1'..=b'9').contains(&b)) { "-" } else { "" };
    format!("{minus}{before}{whole}{rest}{behind}")
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: &str = "bar Turnover by month\n| Month | Turnover | Costs |\n|---|---|---|\n| Jan | € 12,000 | € 8,400 |\n| Feb | € 13,500 | n/a |\n| Mar | -€ 500 | =1+1 |\n";
    #[test]
    fn a_chart_is_read() {
        let (c, told) = read("chart", T).unwrap();
        assert_eq!((c.kind, c.title.as_str(), c.names.len(), c.cats.len()), (Kind::Bar, "Turnover by month", 2, 3));
        assert_eq!(c.vals, [vec![Some(12000.0), Some(13500.0), Some(-500.0)], vec![Some(8400.0), None, None]]);
        let (c, told2) = alone("chart", T).unwrap();
        assert!(c.vals[1][2] == Some(2.0) && told2 == told, "{told2:?}");
        assert!(alone("chart", &T.replace("=1+1", "=B2-B3")).unwrap().0.vals[1][2] == Some(-1500.0));
        assert!(alone("chart", &T.replace("=1+1", "=Other!B2")).unwrap().1.iter().any(|t| t.contains("could not be worked out")));
        assert!(told.len() == 1 && told[0].contains("n/a"), "{told:?}");
        // the kind behind the fence, a title without a kind, a pie that cannot be one, long names
        assert_eq!(read("chart line: \"Costs\"", &T[22..]).unwrap().0.title, "Costs");
        let r = read("chart", &T.replacen("bar Turnover", "Turnover", 1)).unwrap().0;
        assert_eq!((r.kind, r.title.as_str()), (Kind::Bar, "Turnover by month"));
        let (c, told) = read("chart", &T.replacen("bar", "pie", 1)).unwrap();
        assert!(c.kind == Kind::Bar && told.iter().any(|t| t.contains("a pie shows")), "{told:?}");
        assert_eq!(read("chart", &T.replace("Jan", "A very long name for a month")).unwrap().0.kind, Kind::Flat);
        for bad in ["bar Nothing", "bar T\n| A |\n|---|\n| x |", "bar T\n| A | B |\n|---|---|\n| x | y |", "bar T\n| A | B |\n|---|---|"] {
            assert!(read("chart", bad).is_err(), "{bad}");
        }
        assert!(is("chart") && is("Chart bar") && !is("charts") && !is(""));
    }
    #[test]
    fn numbers_are_said_as_excel_shows_them() {
        for (x, form, step, s) in [(1234.5, "", None, "1234.5"), (12345.0, "", None, "12,345"), (0.125, "0.0%", None, "12.5%"), (0.2, "0%", Some(0.1), "20%"), (-1250.0, "\"€\"#,##0.00", None, "-€1,250.00"), (2500.0, "#,##0.00\\ \"€\"", Some(500.0), "2,500 €"), (0.0, "", Some(0.25), "0.00"), (7.0, "0\" kg\"", None, "7 kg")] {
            assert_eq!(said(x, form, step), s, "{x} {form}");
        }
        assert_eq!([0.13, 1.0, 1.3, 2.2, 4.0, 7.0, 1200.0].map(nice), [0.2, 1.0, 2.0, 2.5, 5.0, 10.0, 2000.0]);
    }
    /// every kind with every kind of numbers: a drawing without a hole in it, all inside its frame
    #[test]
    fn the_drawing_stays_in_its_frame() {
        for kind in ["bar", "line", "pie", ""] {
            for rows in [1, 2, 6, 40] {
                for (a, b) in [(1.0, 0.0), (-3.0, 2.0), (0.0, 0.0), (1e9, 1e8), (0.001, 0.0), (-5.0, -1.0)] {
                    for name in ["x", "a name that is as long as they sometimes are in real life", "日本語の名前"] {
                        let t = format!("{kind} T & <b>\n| A | B | C |\n|---|---|---|\n{}", (0..rows).map(|i| format!("| {name} {i} | {} | {} |\n", a + b * i as f64, a)).collect::<String>());
                        let (c, _) = read("chart", &t).unwrap();
                        let s = c.svg();
                        assert!(!s.contains("NaN") && !s.contains("inf") && s.contains("T &amp; &lt;b&gt;"), "{s}");
                        let high: f64 = s.split("viewBox=\"0 0 640 ").nth(1).unwrap().split('"').next().unwrap().parse().unwrap();
                        for (k, most) in [(" x=\"", 641.0), (" y=\"", high)] {
                            for v in s.split(k).skip(1) {
                                let v: f64 = v.split('"').next().unwrap().parse().unwrap();
                                assert!((-1.0..=most).contains(&v), "{kind} {rows} {a} {b} {name}: {k}{v} of {most}\n{s}");
                            }
                        }
                        let x = c.xml("It's", true, 1000);
                        assert!(x.contains("'It''s'!$B$2:$B$") && x.matches('<').count() == x.matches('>').count() && !x.contains("NaN"), "{x}");
                    }
                }
            }
        }
    }
}
