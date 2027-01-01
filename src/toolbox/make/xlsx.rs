// An Excel file from tables (md.rs, or CSV): numbers are numbers, dates are dates, formulas are formulas, one sheet for each table.
// A table begins at A1 with its head, so whoever writes "=SUM(C2:C9)" knows what that is before the file is there.
use super::md::{Al, Block, Run, words};
use super::chart::{self, Chart};
use super::office::{CHART, Parts, REL, chart_at, esc};
use super::sums::{Book, Cell, Sheet, Val, column, form, newer, read, sheets_of, written, written_num};

const S: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// one table on its way into the file
pub struct Table {
    pub name: String,
    pub al: Vec<Al>,
    /// what stands in each cell, and whether it is bold
    pub rows: Vec<Vec<(String, bool)>>,
    /// a chart of it, to its right
    pub chart: Option<Chart>,
}
/// what came out: the file, what each formula gives ("Costs!D5 = 3,070.5"), and what was not taken as it was meant
pub struct Made {
    pub file: Vec<u8>,
    pub sums: Vec<String>,
    pub left: Vec<String>,
    pub sheets: Vec<String>,
}
/// the tables of a text, each named after the heading above it
pub fn tables(l: &[Block]) -> (Vec<Table>, usize, Vec<String>) {
    let (mut out, mut name, mut words_left, mut told): (Vec<Table>, String, usize, Vec<String>) = (vec![], String::new(), 0, vec![]);
    // (headings that gave no sheet its name)
    let (mut used, mut lost): (bool, Vec<String>) = (true, vec![]);
    let plain = |r: &[Run]| (words(r).replace('\n', " ").trim().to_string(), !r.is_empty() && r.iter().all(|r| r.bold || r.text.trim().is_empty()));
    for b in l {
        match b {
            Block::Head(_, r) => {
                if !std::mem::replace(&mut used, false) {
                    lost.push(std::mem::take(&mut name));
                }
                name = words(r);
            }
            Block::Table(al, rows) => {
                used = true;
                out.push(Table { name: name.clone(), al: al.clone(), rows: rows.iter().map(|r| r.iter().map(|c| plain(c)).collect()).collect(), chart: None });
            }
            Block::Code(lang, t) if chart::is(lang) => match chart::read(lang, t) {
                Ok((c, more)) => {
                    told.extend(more);
                    used |= c.title.is_empty();
                    out.push(Table { name: if c.title.is_empty() { name.clone() } else { c.title.clone() }, al: vec![], rows: c.rows.clone(), chart: Some(c) });
                }
                Err(e) => told.push(chart::not(t, &e).replace("Its text is there instead", "It was left out")),
            },
            Block::Rule | Block::Page => {}
            _ => words_left += 1,
        }
    }
    if !used {
        lost.push(name);
    }
    if !lost.is_empty() && !out.is_empty() {
        let l: Vec<String> = lost.iter().take(8).map(|n| format!("\"{}\"", n.replace('\n', " ").chars().take(80).collect::<String>())).collect();
        told.push(format!("no table stands right under {}{}, so no sheet has that name", l.join(", "), if lost.len() > 8 { format!(" and {} more headings", lost.len() - 8) } else { String::new() }));
    }
    (out, words_left, told)
}
/// CSV: the sign that stands equally often in most of its lines, outside of quotes, parts the cells
fn between(t: &str) -> char {
    let l: Vec<String> = t.lines().filter(|l| !l.trim().is_empty()).take(200).map(|l| l.split('"').step_by(2).collect()).collect();
    // in how many lines it stands the usual number of times, and how often that is. `inner`: also a comma between two digits, as in 3,50
    let often = |c: char, inner: bool| {
        let mut n: std::collections::HashMap<usize, usize> = Default::default();
        for l in &l {
            let b = l.as_bytes();
            let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
            *n.entry(l.match_indices(c).filter(|(i, _)| inner || !(*i > 0 && digit(i - 1) && digit(i + 1))).count()).or_default() += 1;
        }
        n.into_iter().filter(|x| x.0 > 0).map(|(k, lines)| (lines, k)).max().unwrap_or((0, 0))
    };
    let other = ['|', ';', '\t'].into_iter().map(|c| (often(c, true), c)).max().unwrap();
    // (where another sign parts most of the lines, such a comma is one of a number)
    if often(',', other.0.0 * 2 <= l.len()) > other.0 { ',' } else if other.0.0 > 0 { other.1 } else { ',' }
}
pub fn csv(t: &str) -> Vec<Vec<(String, bool)>> {
    let by = between(t.trim_start_matches('\u{feff}'));
    let (mut rows, mut row, mut cur, mut quoted) = (vec![], vec![], String::new(), false);
    let t = t.trim_start_matches('\u{feff}');
    let last = t.rfind('"');
    let mut c = t.char_indices().map(|(i, x)| if Some(i) == last { (true, x) } else { (false, x) }).peekable();
    while let Some((last, x)) = c.next() {
        match x {
            '"' if quoted && c.peek().is_some_and(|x| x.1 == '"') => {
                cur.push('"');
                c.next();
            }
            '"' if quoted => quoted = false,
            // (one that nothing closes is a sign of the text)
            '"' if cur.trim().is_empty() && !last => {
                cur.clear();
                quoted = true;
            }
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push((std::mem::take(&mut cur).trim().to_string(), false));
                rows.push(std::mem::take(&mut row));
            }
            x if x == by && !quoted => row.push((std::mem::take(&mut cur).trim().to_string(), false)),
            x => cur.push(x),
        }
    }
    if !cur.is_empty() || !row.is_empty() {
        row.push((cur.trim().to_string(), false));
        rows.push(row);
    }
    rows.retain(|r: &Vec<(String, bool)>| r.iter().any(|c| !c.0.is_empty()));
    rows
}

/// the same as a table for a page or a slide: what is a number stands on the right
pub fn as_block(rows: &[Vec<(String, bool)>]) -> Block {
    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
    let point = point_of(rows.iter().skip(1).flatten().map(|c| c.0.as_str()));
    let al = (0..n)
        .map(|c| {
            // (more than anybody reads is refused later; here it only must not take long)
            if n > 1_000 {
                return Al::Left;
            }
            let l: Vec<&str> = rows.iter().skip(1).filter_map(|r| r.get(c)).map(|c| c.0.as_str()).filter(|t| !t.is_empty()).collect();
            if !l.is_empty() && l.iter().all(|t| number_in(t, point).is_some()) { Al::Right } else { Al::Left }
        })
        .collect();
    Block::Table(al, rows.iter().map(|r| r.iter().map(|(t, _)| vec![Run { text: t.clone(), ..Run::default() }]).collect()).collect())
}

/// "1,250.00", "1.250,00", "12 %", "€ 3.50", "-4" -> the number and how Excel is to show it. None: it is no number
pub fn number(s: &str) -> Option<(f64, String)> {
    number_in(s, None)
}
/// which sign stands before the tenths in a table, by those of its cells that leave no doubt: "3,5", "0,125", "1.250,00" and "1,759 \u{20ac}" are written with a
/// comma, "3.5" and "1,250.00" with a point. None: they do not say, or not the same
pub fn point_of<'a>(l: impl Iterator<Item = &'a str>) -> Option<char> {
    let mut had = [false; 2];
    for s in l {
        let is = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
        let t = s.trim();
        let Some(a) = t.find(|c: char| c.is_ascii_digit()) else { continue };
        let n = t[a..].trim_end_matches(|c: char| !c.is_ascii_digit());
        if !n.chars().all(is) || t[..a].contains(char::is_alphabetic) && !t[..a].contains("EUR") && !t[..a].contains("CHF") || date(t).is_some() || t.ends_with('.') {
            continue;
        }
        let Some(i) = n.rfind([',', '.']) else { continue };
        let (w, p) = (&n[..i], &n[i + 1..]);
        let comma = n[i..].starts_with(',');
        let other = w.contains(if comma { '.' } else { ',' });
        // more than one of the same: they part the thousands, so the other one stands before the tenths
        if w.contains(if comma { ',' } else { '.' }) {
            if !other && p.len() == 3 && n.split([',', '.']).count() != 4 { had[comma as usize] = true }
        } else if other || p.len() != 3 || w == "0" || comma && t.ends_with('\u{20ac}') {
            had[!comma as usize] = true;
        }
    }
    match had {
        [true, false] => Some(','),
        [false, true] => Some('.'),
        _ => None,
    }
}
/// ... in a table whose numbers have `point` before the tenths
pub fn number_in(s: &str, point: Option<char>) -> Option<(f64, String)> {
    let t = s.trim().replace(['\u{a0}', '\u{202f}'], " ");
    let (minus, t) = match t.strip_prefix(['-', '\u{2212}']) {
        Some(r) => (true, r.trim_start().to_string()),
        None => t.strip_prefix('(').and_then(|r| r.strip_suffix(')')).map_or((false, t.clone()), |r| (true, r.to_string())),
    };
    let money = |c: &str| ["\u{20ac}", "$", "\u{a3}", "\u{a5}", "CHF", "EUR", "USD", "GBP", "Euro"].into_iter().find(|m| *m == c);
    let cut = |t: &str| t.find(|c: char| c.is_ascii_digit() || c == '.').unwrap_or(0);
    let (front, r) = t.split_at(cut(&t));
    let end = r.rfind(|c: char| c.is_ascii_digit()).map_or(0, |i| i + 1);
    let (n, back) = r.split_at(end);
    let (front, back) = (front.trim(), back.trim());
    let (front, minus) = front.strip_suffix('-').map_or((front, minus), |f| (f.trim(), true));
    let (f, b, percent) = (money(front), money(back), back == "%");
    if n.is_empty() || (!front.is_empty() && f.is_none()) || (!back.is_empty() && b.is_none() && !percent) || (f.is_some() && !back.is_empty()) {
        return None;
    }
    let groups = |t: &str, by: char| {
        let l: Vec<&str> = t.split(by).collect();
        // (192.168.178.100 is an address)
        let address = by == '.' && l.len() == 4 && l.iter().all(|g| g.parse::<u8>().is_ok());
        l.len() > 1 && !address && (1..=3).contains(&l[0].len()) && !l[0].starts_with('0') && l[1..].iter().all(|g| g.len() == 3) && l.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    // which sign is the point: the last one that is not a group's. "1,250" is a group, "1,5" and "1.250" are not; "1.250 \u{20ac}" is one,
    // for nobody writes tenths of a cent
    let euro = [f, b].iter().flatten().any(|m| matches!(*m, "\u{20ac}" | "EUR" | "Euro"));
    let (whole, part, grouped) = if euro && groups(n, '.') {
        (n.to_string(), String::new(), true)
    } else if let Some(p) = point.filter(|_| n.contains([',', '.'])) {
        let (w, t) = n.rsplit_once(p).unwrap_or((n, ""));
        (w.to_string(), t.to_string(), groups(w, if p == ',' { '.' } else { ',' }) || groups(w, ' '))
    } else if let Some((w, p)) = n.rsplit_once('.').filter(|x| !x.1.contains(',') && !x.0.contains('.')) {
        (w.to_string(), p.to_string(), groups(w, ','))
    } else if let Some((w, p)) = n.rsplit_once(',').filter(|x| !x.1.contains('.') && (x.0.contains('.') || (!groups(n, ',') && !x.0.contains(',')))) {
        (w.to_string(), p.to_string(), groups(w, '.'))
    } else {
        (n.to_string(), String::new(), groups(n, ',') || groups(n, '.') || groups(n, ' '))
    };
    let bare: String = if grouped { whole.replace([',', '.', ' '], "") } else { whole };
    if !(digits(&bare) || (bare.is_empty() && !part.is_empty())) || !(part.is_empty() || digits(&part)) {
        return None;
    }
    // (a number that begins with 0 or has very many digits is a name: a phone, a code, an account)
    if (bare.len() > 1 && bare.starts_with('0')) || bare.len() + part.len() > 15 {
        return None;
    }
    let v: f64 = format!("{}.{}", if bare.is_empty() { "0" } else { &bare }, if part.is_empty() { "0" } else { &part }).parse().ok()?;
    let v = if percent { v / 100.0 } else { v } * if minus { -1.0 } else { 1.0 } + 0.0;
    let dec = if part.is_empty() { String::new() } else { format!(".{}", "0".repeat(part.len())) };
    let base = format!("{}{dec}", if grouped || f.is_some() || b.is_some() { "#,##0" } else { "0" });
    let quote = |m: &str| format!("\"{m}\"");
    let form = match (f, b) {
        (Some(m), _) => format!("{}{}{base}", quote(m), if m.len() > 2 && m.is_ascii() { "\\ " } else { "" }),
        (_, Some(m)) => format!("{base}\\ {}", quote(m)),
        _ if percent => format!("{base}%"),
        _ if dec.is_empty() && !grouped => String::new(),
        _ => base,
    };
    Some((v, form))
}
/// "2026-12-25", "25.12.2026", "2026-12-25 14:30" -> days since 1900 as Excel counts them, and how to show it
pub fn date(s: &str) -> Option<(f64, String)> {
    let (d, t) = s.trim().split_once([' ', 'T']).map_or((s.trim(), None), |x| (x.0, Some(x.1)));
    let n = |s: &str, l: std::ops::RangeInclusive<usize>| if l.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) { s.parse::<i64>().ok() } else { None };
    let (y, m, day, form) = if let [y, m, d] = d.split('-').collect::<Vec<_>>()[..] {
        (n(y, 4..=4)?, n(m, 2..=2)?, n(d, 2..=2)?, "yyyy\\-mm\\-dd")
    } else if let [d, m, y] = d.split('.').collect::<Vec<_>>()[..] {
        (n(y, 4..=4)?, n(m, 1..=2)?, n(d, 1..=2)?, "dd\\.mm\\.yyyy")
    } else {
        return None;
    };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let most = [31, 28 + leap as i64, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1901..=9999).contains(&y) || !(1..=12).contains(&m) || day < 1 || day > most[m as usize - 1] {
        return None;
    }
    // days since 1970 (Hinnant), then from 30 December 1899
    let (yy, mm) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * mm + 2) / 5 + day - 1 - 719_468 + 25_569;
    let clock = match t {
        None => 0.0,
        Some(t) => {
            let p: Vec<&str> = t.split(':').collect();
            let (h, mi) = (n(p[0], 1..=2)?, n(p.get(1)?, 2..=2)?);
            if h > 23 || mi > 59 || p.len() > 2 {
                return None;
            }
            (h * 60 + mi) as f64 / 1440.0
        }
    };
    Some((days as f64 + clock, if t.is_some() { format!("{form}\\ hh:mm") } else { form.into() }))
}
/// how many sheets a file gets at most
const SHEETS: usize = 200;
/// how many columns a sheet has in Excel
const COLUMNS: usize = 16_384;
/// as much of a text as a cell can hold (Excel counts as UTF-16 does)
fn cut(s: &str) -> String {
    let mut n = 0;
    s.chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= 32_767
        })
        .collect()
}
/// a name Excel takes for a sheet, and none twice
fn sheet_name(want: &str, had: &[String]) -> String {
    // (Excel counts as UTF-16 does, and wants no ' at either end)
    let short = |t: &str, most: usize| {
        let mut n = 0;
        let t: String = t.chars().take_while(|c| {
            n += c.len_utf16();
            n <= most
        }).collect();
        t.trim_matches(|c: char| c == '\'' || c.is_whitespace()).to_string()
    };
    let t: String = want.chars().map(|c| if matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\') || (c as u32) < 32 { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = short(&t, 31);
    let t = if t.is_empty() || t.eq_ignore_ascii_case("history") { "Table".into() } else { t };
    let is = |s: &str| had.iter().any(|h| h.to_lowercase() == s.to_lowercase());
    if !is(&t) {
        return t;
    }
    (2..).map(|n| format!("{} {n}", short(&t, 27))).find(|s| !is(s)).unwrap()
}

#[derive(Clone, PartialEq, Default)]
struct Look {
    form: String,
    bold: bool,
    head: bool,
    /// 0 as the kind asks for, 1 middle, 2 right, 3 left
    side: u8,
    wrap: bool,
}
pub fn make(mut l: Vec<Table>, title: &str, when: &str, stop: &dyn Fn() -> bool) -> Result<Made, String> {
    let (mut left, mut sheets, mut names, mut new_ones) = (vec![], vec![], vec![], vec![]);
    let mut looks: Vec<Vec<Vec<Look>>> = vec![];
    if l.is_empty() {
        return Err("There is no table in it. Each sheet is made from a table (| A | B |), named after the heading above it.".into());
    }
    let all: usize = l.iter().map(|t| t.rows.iter().map(Vec::len).sum::<usize>()).sum();
    if all > 1_000_000 {
        return Err(format!("{all} cells are more than can be put into one file here (1,000,000)."));
    }
    if l.iter().any(|t| t.rows.iter().all(Vec::is_empty)) {
        return Err("There is a table without a single cell in it.".into());
    }
    if let Some(n) = l.iter().flat_map(|t| &t.rows).map(Vec::len).find(|n| *n > COLUMNS) {
        return Err(format!("{n} columns are more than a sheet can have ({COLUMNS}). Is it the right file, and are its cells parted by commas, semicolons or tabs?"));
    }
    if l.len() > SHEETS {
        return Err(format!("{} tables are more than one file gets here ({SHEETS}): each is a sheet of its own. Put into one table what belongs together.", l.len()));
    }
    for t in &l {
        names.push(sheet_name(&t.name, &names));
    }
    // (a text longer than a cell can hold loses its end, and that is told)
    let mut long = vec![];
    let mut cut = |s: &str, at: &dyn Fn() -> String| {
        let t = cut(s);
        if t.len() < s.len() {
            long.push(at());
        }
        t
    };
    for (t, name) in l.iter().zip(&names) {
        let (mut rows, mut look) = (vec![], vec![]);
        let point = point_of(t.rows.iter().skip(1).flatten().map(|c| c.0.as_str()));
        for (r, row) in t.rows.iter().enumerate() {
            if r % 1_000 == 0 && stop() {
                return Err("It was stopped.".into());
            }
            let (mut cells, mut lk) = (vec![], vec![]);
            for (c, (s, bold)) in row.iter().enumerate() {
                let side = match t.al.get(c) {
                    Some(Al::Middle) => 1,
                    Some(Al::Right) => 2,
                    _ => 0,
                };
                let at = || format!("{name}!{}{}", column(c), r + 1);
                let mut k = Look { bold: *bold || r == 0, head: r == 0, side, ..Look::default() };
                let cell = if r == 0 || s.is_empty() {
                    Cell::Is(if s.is_empty() { Val::Empty } else { Val::Text(cut(s, &at)) })
                } else if let Some(f) = s.strip_prefix('=').filter(|f| !f.trim().is_empty()) {
                    // (a sheet that is not in this file would be looked for in another one, on this PC or elsewhere)
                    let known = |t| {
                        let mut l = vec![];
                        sheets_of(&t, &mut l);
                        let no = l.iter().find(|n| !names.iter().any(|x| x.eq_ignore_ascii_case(n))).map(|n| n.chars().take(60).collect::<String>());
                        no.map_or(Ok(t), |n| Err(format!("there is no sheet {n} in this file (its sheets: {})", names.iter().take(20).cloned().collect::<Vec<_>>().join("; "))))
                    };
                    match read(f).and_then(known) {
                        Ok(t) => {
                            newer(&t, &mut new_ones);
                            Cell::Sum(t)
                        }
                        Err(e) => {
                            left.push(format!("{}: {} is there as text, because {e}", at(), s.chars().take(120).collect::<String>()));
                            Cell::Is(Val::Text(cut(s, &at)))
                        }
                    }
                } else if let Some((v, form)) = number_in(s, point).or_else(|| date(s)) {
                    k.form = form;
                    Cell::Is(Val::Num(v))
                } else {
                    // ('00123: what a person writes to keep it a text)
                    Cell::Is(Val::Text(cut(s.strip_prefix('\'').unwrap_or(s), &at)))
                };
                k.wrap = matches!(&cell, Cell::Is(Val::Text(t)) if t.chars().count() > 60);
                cells.push(cell);
                lk.push(k);
            }
            rows.push(cells);
            look.push(lk);
        }
        sheets.push(Sheet { name: name.clone(), rows });
        looks.push(look);
    }
    if !long.is_empty() {
        left.push(format!("a cell holds 32,767 letters at most: the end of the text is missing in {}{}", long.iter().take(8).cloned().collect::<Vec<_>>().join(", "), if long.len() > 8 { format!(" and {} more", long.len() - 8) } else { String::new() }));
    }
    // the head of numbers stands over them: on the right; a date reads from the left like the words around it
    for (sh, look) in sheets.iter().zip(&mut looks) {
        let cols = sh.rows.iter().map(Vec::len).max().unwrap_or(0);
        // (numbers and other things in each column)
        let mut n = vec![(0, 0); cols];
        for (row, k) in sh.rows.iter().zip(look.iter_mut()).skip(1) {
            for ((cell, k), n) in row.iter().zip(k).zip(&mut n) {
                let day = k.form.contains("yy");
                match cell {
                    Cell::Is(Val::Empty) => {}
                    Cell::Sum(_) => n.0 += 1,
                    Cell::Is(Val::Num(_)) if !day => n.0 += 1,
                    _ => n.1 += 1,
                }
                if day && k.side == 0 {
                    k.side = 3;
                }
            }
        }
        for (k, n) in look.first_mut().into_iter().flatten().zip(n) {
            if k.side == 0 && n.0 > n.1 {
                k.side = 2;
            }
        }
    }
    // a formula looks like what it comes from, also over some steps (a sum of sums); one that divides like by like is a share if its head says %
    for _ in 0..4 {
        let mut new = vec![];
        for (n, sh) in sheets.iter().enumerate() {
            let of = |s: &Option<String>, p: (usize, usize)| {
                let i = s.as_ref().map_or(Some(n), |s| sheets.iter().position(|x: &Sheet| x.name.eq_ignore_ascii_case(s)))?;
                let known = matches!(sheets[i].rows.get(p.0)?.get(p.1)?, Cell::Is(Val::Num(_))) || !looks[i][p.0][p.1].form.is_empty();
                known.then(|| looks[i][p.0][p.1].form.clone())
            };
            for (r, row) in sh.rows.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    if let Cell::Sum(t) = cell
                        && let Some(f) = form(t, &of).map(|f| match f.as_str() {
                            "ratio" if l[n].rows[0].get(c).is_some_and(|h| h.0.contains('%')) && !written(t).contains("100") => "0.0%".into(),
                            "ratio" => "0.00".into(),
                            _ => f,
                        })
                        && f != looks[n][r][c].form
                    {
                        new.push((n, r, c, f));
                    }
                }
            }
        }
        if new.is_empty() {
            break;
        }
        for (n, r, c, f) in new {
            looks[n][r][c].form = f;
        }
    }
    let book = Book::new(&sheets, stop);
    let (mut sums, mut kinds, mut p): (Vec<String>, Vec<Look>, Parts) = (vec![], vec![Look::default()], Parts::default());
    let mut unknown = 0;
    for (n, (sh, look)) in sheets.iter().zip(&looks).enumerate() {
        let cols = sh.rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut wide = vec![6usize; cols];
        let mut data = String::new();
        for (r, row) in sh.rows.iter().enumerate() {
            if r % 1_000 == 0 && stop() {
                return Err("It was stopped.".into());
            }
            data += &format!("<row r=\"{}\">", r + 1);
            for (c, cell) in row.iter().enumerate() {
                let mut k = look[r][c].clone();
                let at = format!("{}{}", column(c), r + 1);
                let (v, f) = match cell {
                    Cell::Is(v) => (Some(v.clone()), None),
                    Cell::Sum(t) => (book.at(n, r, c, 0), Some(written(t))),
                };
                // (a mean of whole numbers is rarely whole: nothing of it is hidden)
                if let (Some(Val::Num(x)), true) = (&v, f.is_some() && !k.form.contains('.') && !k.form.contains("yy")) {
                    let of_100 = if k.form.contains('%') { x * 100.0 } else { *x };
                    if (of_100 - of_100.round()).abs() > 1e-9 {
                        k.form = if k.form.is_empty() { "0.00".into() } else { k.form.replacen("#0", "#0.00", 1).replace("0%", "0.0%") };
                    }
                }
                let s = kinds.iter().position(|x| *x == k).unwrap_or_else(|| {
                    kinds.push(k.clone());
                    kinds.len() - 1
                });
                if let Some(f) = &f {
                    let shown = match &v {
                        Some(Val::Num(x)) => shown(*x),
                        Some(Val::Text(t)) => format!("\"{t}\""),
                        Some(Val::Bool(b)) => b.to_string().to_uppercase(),
                        Some(Val::Bad(b)) => format!("{b} (a mistake)"),
                        _ => {
                            unknown += 1;
                            "worked out by Excel when it opens the file".into()
                        }
                    };
                    sums.push(format!("{}!{at} = {shown}   (={f})", sh.name));
                }
                let f = f.map(|f| format!("<f>{}</f>", esc(&f))).unwrap_or_default();
                let long = |t: &str| t.chars().count().min(60);
                let (kind, v, w) = match v {
                    Some(Val::Num(x)) => ("", format!("<v>{}</v>", written_num(x)), shown(x).len() + if k.form.contains("yyyy") { 6 } else { k.form.matches('"').count() + 2 }),
                    Some(Val::Bool(b)) => (" t=\"b\"", format!("<v>{}</v>", b as u8), 5),
                    Some(Val::Bad(b)) if b.starts_with('#') => (" t=\"e\"", format!("<v>{b}</v>"), b.len()),
                    Some(Val::Text(t)) if !f.is_empty() => (" t=\"str\"", format!("<v>{}</v>", esc(&t)), long(&t)),
                    Some(Val::Text(t)) => (" t=\"inlineStr\"", format!("<is><t xml:space=\"preserve\">{}</t></is>", esc(&t)), long(&t)),
                    _ => ("", String::new(), 4),
                };
                wide[c] = wide[c].max(w);
                data += &format!("<c r=\"{at}\" s=\"{s}\"{kind}>{f}{v}</c>");
            }
            data += "</row>";
        }
        let cols: String = std::iter::once("<cols>".to_string()).chain(wide.iter().enumerate().map(|(i, w)| format!("<col min=\"{0}\" max=\"{0}\" width=\"{1:.1}\" customWidth=\"1\"/>", i + 1, *w as f64 * 1.08 + 3.0))).chain(["</cols>".to_string()]).collect();
        // (the head stays in sight)
        let view = format!("<sheetViews><sheetView workbookViewId=\"0\"{}><pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/><selection pane=\"bottomLeft\"/></sheetView></sheetViews>", if n == 0 { " tabSelected=\"1\"" } else { "" });
        let mut drawing = "";
        if let Some(c) = &mut l[n].chart {
            // (beside the table, as wide as eight columns; what lies needs more rows)
            c.fill(|r, col| book.at(n, r, col, 0));
            let (from, rows) = (wide.len() + 1, (c.high() / 15.0).ceil() as usize);
            p.xml(&format!("xl/charts/chart{}.xml", n + 1), CHART, c.xml(&sh.name, false, 1000));
            let place = |t: &str, col: usize, row: usize| format!("<xdr:{t}><xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:{t}>");
            let name = format!("xl/drawings/drawing{}.xml", n + 1);
            p.xml(&name, "application/vnd.openxmlformats-officedocument.drawing+xml", format!("<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{REL}\"><xdr:twoCellAnchor>{}{}<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"Chart 1\" descr=\"{}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>{}</xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>", place("from", from, 1), place("to", from + 9, 1 + rows), esc(&c.alt()), chart_at("rId1")));
            p.rels(&name, &[("rId1".into(), "chart".into(), format!("../charts/chart{}.xml", n + 1), false)]);
            p.rels(&format!("xl/worksheets/sheet{}.xml", n + 1), &[("rId1".into(), "drawing".into(), format!("../drawings/drawing{}.xml", n + 1), false)]);
            drawing = "<drawing r:id=\"rId1\"/>";
        }
        p.xml(&format!("xl/worksheets/sheet{}.xml", n + 1), &format!("{S}.worksheet+xml"), format!("<worksheet xmlns=\"{NS}\" xmlns:r=\"{REL}\">{view}<sheetFormatPr defaultRowHeight=\"15\"/>{cols}<sheetData>{data}</sheetData><pageMargins left=\"0.6\" right=\"0.6\" top=\"0.7\" bottom=\"0.7\" header=\"0.3\" footer=\"0.3\"/><pageSetup orientation=\"landscape\" fitToHeight=\"0\"/>{drawing}</worksheet>").replacen("<sheetViews>", "<sheetPr><pageSetUpPr fitToPage=\"1\"/></sheetPr><sheetViews>", 1));
    }
    let list: String = names.iter().enumerate().map(|(i, n)| format!("<sheet name=\"{}\" sheetId=\"{1}\" r:id=\"rId{1}\"/>", esc(n), i + 1)).collect();
    p.xml("xl/workbook.xml", &format!("{S}.sheet.main+xml"), format!("<workbook xmlns=\"{NS}\" xmlns:r=\"{REL}\"><sheets>{list}</sheets><calcPr calcId=\"191029\" fullCalcOnLoad=\"1\"/></workbook>"));
    p.xml("xl/styles.xml", &format!("{S}.styles+xml"), styles(&kinds));
    let mut r: Vec<(String, String, String, bool)> = (1..=names.len()).map(|i| (format!("rId{i}"), "worksheet".into(), format!("worksheets/sheet{i}.xml"), false)).collect();
    r.push(("styles".into(), "styles".into(), "styles.xml".into(), false));
    p.rels("xl/workbook.xml", &r);
    p.props(title, when);
    if !new_ones.is_empty() {
        left.push(format!("only newer versions of Excel know {}; an older one shows #NAME? there", new_ones.join(", ")));
    }
    if unknown > 0 {
        left.push(format!("{unknown} formula{} not worked out here: Excel does it on opening, a program that only shows the file shows nothing there", if unknown == 1 { " is" } else { "s are" }));
    }
    Ok(Made { file: p.file("xl/workbook.xml"), sums, left, sheets: names })
}
/// a number for reading: without the crumbs of a sum in halves
pub fn shown(x: f64) -> String {
    let r = (x * 1e9).round() / 1e9;
    if x.abs() < 1e6 && r != 0.0 { r } else { x }.to_string()
}
fn styles(l: &[Look]) -> String {
    let mut forms: Vec<&str> = l.iter().map(|k| k.form.as_str()).filter(|f| !f.is_empty()).collect();
    forms.sort();
    forms.dedup();
    let num: String = forms.iter().enumerate().map(|(i, f)| format!("<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>", 164 + i, esc(f))).collect();
    let xf: String = l
        .iter()
        .map(|k| {
            let n = forms.iter().position(|f| *f == k.form).map_or(0, |i| 164 + i);
            let side = ["", " horizontal=\"center\"", " horizontal=\"right\" indent=\"1\"", " horizontal=\"left\""][k.side as usize];
            // (all of a row at the top, also beside a cell of several lines)
            let al = format!("<alignment{side} vertical=\"{}\"{}/>", if k.head { "center" } else { "top" }, if k.wrap { " wrapText=\"1\"" } else { "" });
            format!("<xf numFmtId=\"{n}\" fontId=\"{}\" fillId=\"{}\" borderId=\"{}\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyAlignment=\"1\">{al}</xf>", k.bold as u8, if k.head { 2 } else { 0 }, k.head as u8)
        })
        .collect();
    let font = |b: &str| format!("<font>{b}<sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font>");
    format!(
        "<styleSheet xmlns=\"{NS}\">{}<fonts count=\"2\">{}{}</fonts><fills count=\"3\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill><fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFEEF1F6\"/><bgColor indexed=\"64\"/></patternFill></fill></fills><borders count=\"2\"><border><left/><right/><top/><bottom/><diagonal/></border><border><left/><right/><top/><bottom style=\"thin\"><color rgb=\"FF9AA5B8\"/></bottom><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{}\">{xf}</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>",
        if num.is_empty() { String::new() } else { format!("<numFmts count=\"{}\">{num}</numFmts>", forms.len()) },
        font(""),
        font("<b/>"),
        l.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_a_number_and_what_only_looks_like_one() {
        for (s, want) in [
            ("5", "5 "), ("-4.50", "-4.5 0.00"), ("1,250", "1250 #,##0"), ("1,250.00", "1250 #,##0.00"), ("1.250,00", "1250 #,##0.00"), ("1,5", "1.5 0.0"), ("1.250", "1.25 0.000"), ("1.250 \u{20ac}", "1250 #,##0\\ \"\u{20ac}\""), ("\u{20ac}1.250.000", "1250000 \"\u{20ac}\"#,##0"), ("EUR 1.250,50", "1250.5 \"EUR\"\\ #,##0.00"), ("$1.250", "1.25 \"$\"#,##0.000"), ("1.250.000", "1250000 #,##0"), ("12%", "0.12 0%"), ("12.5 %", "0.125 0.0%"), (".5", "0.5 0.0"),
            ("\u{20ac} 1,250.00", "1250 \"\u{20ac}\"#,##0.00"), ("3.50 \u{20ac}", "3.5 #,##0.00\\ \"\u{20ac}\""), ("-$20", "-20 \"$\"#,##0"), ("$-20", "-20 \"$\"#,##0"), ("(300)", "-300 "), ("CHF 5", "5 \"CHF\"\\ #,##0"), ("0", "0 "), ("0.07", "0.07 0.00"), ("10 000", "10000 #,##0"),
            ("00123", "-"), ("+49 30 1234", "-"), ("030 1234567", "-"), ("1.2.3", "-"), ("12a", "-"), ("a12", "-"), ("1234567890123456", "-"), ("12-14", "-"), ("3/4", "-"), ("", "-"), ("%", "-"), ("1,25,00", "-"), ("5 m", "-"), ("192.168.0.1", "-"), ("$5%", "-"),
        ] {
            assert_eq!(number(s).map_or("-".into(), |x| format!("{} {}", x.0, x.1)), want, "{s}");
        }
        for (s, want) in [("2026-12-25", "46381 yyyy\\-mm\\-dd"), ("25.12.2026", "46381 dd\\.mm\\.yyyy"), ("2026-12-25 12:00", "46381.5 yyyy\\-mm\\-dd\\ hh:mm"), ("2024-02-29", "45351 yyyy\\-mm\\-dd"), ("2023-02-29", "-"), ("2026-13-01", "-"), ("1.2.3", "-"), ("2026-12-25 25:00", "-"), ("1899-01-01", "-")] {
            assert_eq!(date(s).map_or("-".into(), |x| format!("{} {}", x.0, x.1)), want, "{s}");
        }
    }
    /// what a table writes in one cell without a doubt counts for the others
    #[test]
    fn a_table_writes_its_numbers_in_one_way() {
        let t = |l: &[&str]| {
            let p = point_of(l.iter().copied());
            l.iter().map(|s| number_in(s, p).map_or("-".to_string(), |x| x.0.to_string())).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(t(&["1.250", "3,5", "0,125", "12.000.000"]), "1250 3.5 0.125 12000000");
        assert_eq!(t(&["1,250", "3.5", "0.125", "1.250"]), "1250 3.5 0.125 1.25");
        assert_eq!(t(&["1,759 \u{20ac}", "1,689 \u{20ac}"]), "1.759 1.689");
        assert_eq!(t(&["0,125"]), "0.125");
        // nothing says how, or both ways stand in it
        assert_eq!((t(&["1.250", "1,250"]), t(&["1,5", "2.5", "1,250"])), ("1.25 1250".into(), "1.5 2.5 1250".into()));
        assert_eq!(t(&["192.168.178.100", "25.12.2026", "50 Euro", "x"]), "- - 50 -");
    }
    #[test]
    fn sheets_have_names_excel_takes() {
        let mut had = vec![];
        for (s, want) in [("Costs", "Costs"), ("costs", "costs 2"), ("", "Table"), ("a/b: [c]?", "a b c"), ("'x'", "x"), ("Everything about the customers' needs", "Everything about the customers"), ("\u{1f680} Launch plan for the second quarter", "\u{1f680} Launch plan for the second q"), ("\u{1f680} Launch plan for the second quiz", "\u{1f680} Launch plan for the seco 2"), ("A very long heading that does not fit there", "A very long heading that does n"), ("A very long heading that does not fit here", "A very long heading that do 2")] {
            let n = sheet_name(s, &had);
            assert!(n == want && n.encode_utf16().count() <= 31, "{s}: {n}");
            had.push(n);
        }
    }
    /// a sheet that is not in this file would be looked for in another one: on this PC, on another computer, on the internet
    #[test]
    fn only_sheets_of_the_same_file() {
        let t = |f: &str| {
            let row = |a: &str, b: &str| vec![(a.to_string(), false), (b.to_string(), false)];
            let two = Table { name: "Other one".into(), al: vec![], rows: vec![row("a", "b"), row("1", "2")], chart: None };
            let m = make(vec![Table { name: "One".into(), al: vec![], rows: vec![row("a", "b"), row("1", f)], chart: None }, two], "", "2026-12-25T21:00:00Z", &|| false).unwrap();
            (m.sums.len() == 1, m.left.join(" "))
        };
        for f in ["='https://a.example/[b.xlsx]S'!A1", r"='\\a.example\s\[b.xlsx]S'!A1", r"='C:\x\[b.xlsx]S'!A1", "=SUM(A2,'[b.xlsx]One'!A1)", "=Three!A1", "=IF(A2>0,1,-Three!A1)", "=SUMPRODUCT((Three!A1:A2=1)*1)", "=_xlws._xlfn.WEBSERVICE(\"https://a.example\")"] {
            let (sum, left) = t(f);
            assert!(!sum && left.contains("is there as text, because"), "{f}: {left}");
        }
        for f in ["='Other one'!A2+1", "=other_one", "=One!A2", "='OTHER ONE'!B2*2"] {
            assert_eq!(t(f).0, f != "=other_one", "{f}: {}", t(f).1);
        }
    }
    fn one(name: &str, rows: &[&[&str]]) -> Table {
        Table { name: name.into(), al: vec![], rows: rows.iter().map(|r| r.iter().map(|c| (c.to_string(), false)).collect()).collect(), chart: None }
    }
    fn made(l: Vec<Table>) -> Result<Made, String> {
        make(l, "", "2026-12-25T21:00:00Z", &|| false)
    }
    /// where the plus or minus comes last, Excel makes 0 of what is nearly nothing; what counts on with it sees 0
    #[test]
    fn nearly_nothing_is_nothing() {
        let f = |a: &str, b: &str, c: &str, f: &str| made(vec![one("T", &[&["a", "b", "c", "d", "e"], &[a, b, c, f, "=IF(D2=0,\"ok\",\"off\")"]])]).unwrap().sums.iter().map(|s| s.split("   (").next().unwrap().replace("T!", "")).collect::<Vec<_>>().join("; ");
        assert_eq!(f("0.1", "0.2", "0.3", "=A2+B2-C2"), "D2 = 0; E2 = \"ok\"");
        assert!(f("0.1", "0.2", "0.3", "=1*(A2+B2-C2)").ends_with("\"off\""));
        assert!(f("1", "2", "3", "=(1+7*2^-52)-A2").ends_with("\"ok\"") && f("1", "2", "3", "=(1+8*2^-52)-A2").ends_with("\"off\""));
        assert_eq!(f("5", "5", "-0", "=-(A2-B2)"), "D2 = 0; E2 = \"ok\"");
    }
    /// what Excel would call damaged, and what would be gone without a word
    #[test]
    fn a_file_excel_opens_with_all_that_was_in_it() {
        assert!(made(vec![one("T", &[])]).is_err() && made(vec![one("T", &[&[], &[]])]).is_err());
        let wide = vec!["a"; 16_385];
        assert!(made(vec![one("T", &[&wide])]).is_err_and(|e| e.contains("16384")) && made(vec![one("T", &[&wide[1..]])]).is_ok());
        for (f, why) in [(format!("=IF(A2>1,\"{}\",\"\")", "w".repeat(256)), "255 letters"), (format!("=SUM({})", vec![format!("SUM({})", vec!["1E14"; 200].join(",")); 6].join(",")), "too long")] {
            let m = made(vec![one("T", &[&["a", "b"], &["1", &f]])]).unwrap();
            assert!(m.sums.is_empty() && m.left[0].contains(why), "{:?}", m.left);
        }
        let long = "w".repeat(40_000);
        let m = made(vec![one("T", &[&["a", "b"], &["1", &long]])]).unwrap();
        assert!(m.left.len() == 1 && m.left[0].contains("missing in T!B2"), "{:?}", m.left);
        // a heading that names no sheet is told
        let l = super::super::md::blocks("# Offer 17 for Alex\n\n## Costs\n\n|a|\n|-|\n|1|\n\n## Notes\n");
        let (t, _, told) = tables(&l);
        assert!(t.len() == 1 && t[0].name == "Costs" && told.len() == 1 && told[0].contains("\"Offer 17 for Alex\", \"Notes\""), "{told:?}");
        assert!(tables(&super::super::md::blocks("# Costs\n\nWords.\n\n|a|\n|-|\n|1|\n\n|b|\n|-|\n|1|")).2.is_empty());
    }
    #[test]
    fn csv_as_it_comes() {
        let said = |t: &str| csv(t).iter().map(|r| r.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join("|")).collect::<Vec<_>>().join("/");
        assert_eq!(said("a,b\n1,\"12 inch\n2,x\n"), "a|b/1|\"12 inch/2|x");
        assert_eq!(said("a,b\n\"1,5\",\"x \"\"y\"\"\"\n2,\"\"\n"), "a|b/1,5|x \"y\"/2|");
        let t = |s: &str| csv(s).iter().map(|r| r.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join("|")).collect::<Vec<_>>().join("/");
        assert_eq!(t("a,b\r\n1,\"x, \"\"y\"\"\nz\"\r\n"), "a|b/1|x, \"y\"\nz");
        assert_eq!(t("\u{feff}a;b\n1,5;2\n"), "a|b/1,5|2");
        assert_eq!(t("a\tb\n1\t\n"), "a|b/1|");
        // lines of a bank above the table, and numbers with a comma
        assert_eq!(t("My account\nFrom, to: May\n\nDay;Text;Sum\n1.5.;Rent;-500,00\n2.5.;Food, drink;-20,50\n3.5.;Pay;1.000,00\n"), "My account/From, to: May/Day|Text|Sum/1.5.|Rent|-500,00/2.5.|Food, drink|-20,50/3.5.|Pay|1.000,00");
        assert_eq!(t("0,5;1,2;3,4\n1,5;2,2;4,4\n"), "0,5|1,2|3,4/1,5|2,2|4,4");
        assert_eq!((t("1,2,3\n4,5,6\n"), t("one\ntwo\n")), ("1|2|3/4|5|6".into(), "one/two".into()));
    }
}
