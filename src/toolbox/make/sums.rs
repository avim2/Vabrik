// Formulas of a table (make_file): checked before they go into a file, because one that Excel cannot read makes it call the whole file damaged,
// and worked out here as far as the common ones go, so that whoever made the table sees at once whether its sums are right.
use std::cell::{Cell as Cell_, RefCell};
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Empty,
    Num(f64),
    Text(String),
    Bool(bool),
    /// "#DIV/0!" and such
    Bad(&'static str),
}
#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Text(String),
    Word(String),
    Op(&'static str),
    Open,
    Close,
    Comma,
}
/// a table: what stands in each cell, by row and column from 0. A formula is its tree
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
}
#[derive(Clone, Debug)]
pub enum Cell {
    Is(Val),
    Sum(Tree),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Tree {
    Is(Val),
    /// sheet; row, column; row, column of the other end; as it was written ($A$1)
    Ref(Option<String>, (usize, usize), Option<(usize, usize)>, String),
    Minus(Box<Tree>),
    Percent(Box<Tree>),
    Two(&'static str, Box<Tree>, Box<Tree>),
    Call(String, Vec<Tree>),
}
/// the functions that may stand in a file made here, each with how many values it takes: only these, so nothing that fetches from elsewhere or
/// starts something gets in under a name nobody thought of. Another number of values, and Excel calls the whole file damaged
const KNOWN: &str = "ABS 1 ACOS 1 ACOSH 1 ADDRESS 2-5 AND 1- AREAS 1 ASIN 1 ASINH 1 ATAN 1 ATAN2 2 ATANH 1 AVEDEV 1- AVERAGE 1- AVERAGEA 1- AVERAGEIF 2-3 AVERAGEIFS 3- \
BAHTTEXT 1 BIN2DEC 1 BIN2HEX 1-2 BIN2OCT 1-2 BINOMDIST 4 CEILING 2 CHAR 1 CHITEST 2 CHOOSE 2- CLEAN 1 CODE 1 COLUMN 0-1 COLUMNS 1 COMBIN 2 \
CONCATENATE 1- CONFIDENCE 3 CONVERT 3 CORREL 2 COS 1 COSH 1 COUNT 1- COUNTA 1- COUNTBLANK 1 COUNTIF 2 COUNTIFS 2- COVAR 2 CUMIPMT 6 CUMPRINC 6 DATE 3 \
DATEDIF 3 DATEVALUE 1 DAVERAGE 3 DAY 1 DAYS360 2-3 DB 4-5 DCOUNT 3 DCOUNTA 3 DDB 4-5 DEC2BIN 1-2 DEC2HEX 1-2 DEC2OCT 1-2 DEGREES 1 DELTA 1-2 DEVSQ 1- \
DGET 3 DISC 4-5 DMAX 3 DMIN 3 DOLLAR 1-2 DOLLARDE 2 DOLLARFR 2 DSUM 3 DURATION 5-6 EDATE 2 EFFECT 2 EOMONTH 2 ERF 1-2 ERROR.TYPE 1 EVEN 1 EXACT 2 \
EXP 1 EXPONDIST 3 FACT 1 FACTDOUBLE 1 FALSE 0 FIND 2-3 FISHER 1 FISHERINV 1 FIXED 1-3 FLOOR 2 FORECAST 3 FV 3-5 GAMMALN 1 GCD 1- GEOMEAN 1- \
GESTEP 1-2 HARMEAN 1- HEX2BIN 1-2 HEX2DEC 1 HEX2OCT 1-2 HLOOKUP 3-4 HOUR 1 HYPGEOMDIST 4 IF 2-3 IFERROR 2 INDEX 2-4 INT 1 INTERCEPT 2 IPMT 4-6 \
IRR 1-2 ISBLANK 1 ISERR 1 ISERROR 1 ISEVEN 1 ISLOGICAL 1 ISNA 1 ISNONTEXT 1 ISNUMBER 1 ISODD 1 ISPMT 4 ISREF 1 ISTEXT 1 KURT 1- LARGE 2 LCM 1- \
LEFT 1-2 LEN 1 LN 1 LOG 1-2 LOG10 1 LOGNORMDIST 3 LOOKUP 2-3 LOWER 1 MATCH 2-3 MAX 1- MAXA 1- MDURATION 5-6 MEDIAN 1- MID 3 MIN 1- MINA 1- MINUTE 1 \
MIRR 3 MOD 2 MODE 1- MONTH 1 MROUND 2 MULTINOMIAL 1- N 1 NA 0 NETWORKDAYS 2-3 NETWORKDAYS.INTL 2-4 NOMINAL 2 NORMDIST 4 NORMINV 3 NORMSDIST 1 \
NORMSINV 1 NOT 1 NOW 0 NPER 3-5 NPV 2- OCT2DEC 1 ODD 1 OFFSET 3-5 OR 1- PEARSON 2 PERCENTILE 2 PERCENTRANK 2-3 PERMUT 2 PI 0 PMT 3-5 POISSON 3 \
POWER 2 PPMT 4-6 PRICE 6-7 PRODUCT 1- PROPER 1 PV 3-5 QUARTILE 2 QUOTIENT 2 RADIANS 1 RAND 0 RANDBETWEEN 2 RANK 2-3 RATE 3-6 REPLACE 4 REPT 2 \
RIGHT 1-2 ROMAN 1-2 ROUND 2 ROUNDDOWN 2 ROUNDUP 2 ROW 0-1 ROWS 1 RSQ 2 SEARCH 2-3 SECOND 1 SERIESSUM 4 SIGN 1 SIN 1 SINH 1 SKEW 1- SLN 3 SLOPE 2 \
SMALL 2 SQRT 1 SQRTPI 1 STANDARDIZE 3 STDEV 1- STDEVA 1- STDEVP 1- STDEVPA 1- STEYX 2 SUBSTITUTE 3-4 SUBTOTAL 2- SUM 1- SUMIF 2-3 SUMIFS 3- \
SUMPRODUCT 1- SUMSQ 1- SYD 4 T 1 TAN 1 TANH 1 TDIST 3 TEXT 2 TIME 3 TIMEVALUE 1 TINV 2 TODAY 0 TRIM 1 TRIMMEAN 2 TRUE 0 TRUNC 1-2 TTEST 4 TYPE 1 \
UPPER 1 VALUE 1 VAR 1- VARA 1- VARP 1- VARPA 1- VDB 5-7 VLOOKUP 3-4 WEEKDAY 1-2 WEEKNUM 1-2 WEIBULL 4 WORKDAY 2-3 WORKDAY.INTL 2-4 XIRR 2-3 XNPV 3 \
YEAR 1 YEARFRAC 2-3 YIELD 6-7 ZTEST 2-3 ";
/// the same for those that came after the form of the file was fixed (2010, 2013): they are written with a mark before the name
const MARKED: &str = "ACOT 1 ACOTH 1 AGGREGATE 3- ARABIC 1 BASE 2-3 BINOM.DIST 4 BITAND 2 BITLSHIFT 2 BITOR 2 BITRSHIFT 2 BITXOR 2 CEILING.MATH 1-3 CHISQ.TEST 2 COMBINA 2 \
CONFIDENCE.NORM 3 CONFIDENCE.T 3 COT 1 COTH 1 COVARIANCE.P 2 COVARIANCE.S 2 CSC 1 CSCH 1 DAYS 2 DECIMAL 2 EXPON.DIST 3 FLOOR.MATH 1-3 FORMULATEXT 1 \
GAMMA 1 GAUSS 1 IFNA 2 ISFORMULA 1 ISOWEEKNUM 1 LOGNORM.DIST 4 MODE.SNGL 1- NORM.DIST 4 NORM.INV 3 NORM.S.DIST 2 NORM.S.INV 1 NUMBERVALUE 1-3 \
PDURATION 3 PERCENTILE.EXC 2 PERCENTILE.INC 2 PERCENTRANK.EXC 2-3 PERCENTRANK.INC 2-3 PERMUTATIONA 2 PHI 1 POISSON.DIST 3 QUARTILE.EXC 2 \
QUARTILE.INC 2 RANK.AVG 2-3 RANK.EQ 2-3 RRI 3 SEC 1 SECH 1 SHEET 0-1 SHEETS 0-1 SKEW.P 1- STDEV.P 1- STDEV.S 1- T.DIST 3 T.DIST.2T 2 T.DIST.RT 2 \
T.INV 2 T.INV.2T 2 T.TEST 4 UNICHAR 1 UNICODE 1 VAR.P 1- VAR.S 1- WEIBULL.DIST 4 XOR 1- Z.TEST 2-3 ";
/// and for those that only newer versions have (2019, 365)
const NEWER: &str = "CONCAT 1- FORECAST.LINEAR 3 IFS 2- MAXIFS 3- MINIFS 3- SWITCH 3- TEXTAFTER 2-6 TEXTBEFORE 2-6 TEXTJOIN 3- XLOOKUP 3-6 XMATCH 2-4 ";
/// these give several cells at once
const SPREAD: [&str; 26] = ["FILTER", "UNIQUE", "SORT", "SORTBY", "SEQUENCE", "RANDARRAY", "TEXTSPLIT", "VSTACK", "HSTACK", "TAKE", "DROP", "CHOOSECOLS", "CHOOSEROWS", "EXPAND", "TOCOL", "TOROW", "WRAPCOLS", "WRAPROWS", "TRANSPOSE", "FREQUENCY", "MMULT", "MINVERSE", "LINEST", "LOGEST", "TREND", "GROWTH"];
/// these fetch from elsewhere, start something, or read what is on the PC
const SHUT: [&str; 14] = ["WEBSERVICE", "FILTERXML", "HYPERLINK", "CALL", "REGISTER", "REGISTER.ID", "RTD", "DDE", "EXEC", "IMAGE", "SQL.REQUEST", "INDIRECT", "INFO", "CELL"];
#[derive(Clone, Copy, PartialEq)]
enum Age {
    Known,
    Marked,
    Newer,
}
/// every function that may stand in a file: since when it is there, and how many values it takes
static ALL: LazyLock<HashMap<&str, (Age, usize, usize)>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    for (age, l) in [(Age::Known, KNOWN), (Age::Marked, MARKED), (Age::Newer, NEWER)] {
        let w: Vec<&str> = l.split_whitespace().collect();
        for x in w.chunks_exact(2) {
            let (a, b) = x[1].split_once('-').unwrap_or((x[1], x[1]));
            m.insert(x[0], (age, a.parse().unwrap_or(0), b.parse().unwrap_or(254)));
        }
    }
    m
});
fn age(name: &str) -> Option<Age> {
    ALL.get(name).map(|x| x.0)
}
/// must this value of the function be cells, not a number or a text?
fn wants_cells(name: &str, i: usize) -> bool {
    match name {
        "COUNTIF" | "COUNTBLANK" | "ROW" | "COLUMN" | "OFFSET" | "AREAS" | "FORMULATEXT" | "ISFORMULA" => i == 0,
        "SUMIF" | "AVERAGEIF" | "DSUM" | "DAVERAGE" | "DCOUNT" | "DCOUNTA" | "DGET" | "DMAX" | "DMIN" => i != 1,
        "COUNTIFS" => i % 2 == 0,
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => i == 0 || i % 2 == 1,
        "RANK" | "RANK.EQ" | "RANK.AVG" => i == 1,
        "SUBTOTAL" => i > 0,
        "AGGREGATE" => i > 1,
        _ => false,
    }
}
/// does a range as a value of this function stand for one cell of it?
fn single(name: &str) -> bool {
    matches!(name, "IF" | "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "ABS" | "INT" | "SQRT" | "IFERROR" | "IFNA" | "NOT" | "LEN" | "LEFT" | "RIGHT" | "MID" | "UPPER" | "LOWER" | "TRIM" | "TEXT" | "VALUE" | "YEAR" | "MONTH" | "DAY" | "MOD" | "POWER" | "CONCATENATE")
}
/// a range where one value belongs: Excel would take one cell of it and say nothing. Only SUMPRODUCT works with whole ranges
fn one_each(t: &Tree, many: bool) -> Result<(), String> {
    match t {
        Tree::Ref(_, _, Some(_), r) if !many => Err(format!("{r} stands where one value belongs (SUMPRODUCT multiplies whole ranges, SUMIF adds up by a condition)")),
        Tree::Minus(x) | Tree::Percent(x) => one_each(x, many),
        Tree::Two(_, a, b) => one_each(a, many).and_then(|_| one_each(b, many)),
        Tree::Call(n, l) => l.iter().try_for_each(|x| one_each(x, n == "SUMPRODUCT" || (many && n != "IF") || (matches!(x, Tree::Ref(..)) && !single(n)))),
        _ => Ok(()),
    }
}

fn tokens(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let (mut out, mut i) = (vec![], 0);
    while i < c.len() {
        let x = c[i];
        match x {
            ' ' | '\t' | '\n' => {}
            '(' => out.push(Tok::Open),
            ')' => out.push(Tok::Close),
            ',' | ';' => out.push(Tok::Comma),
            '"' => {
                let mut t = String::new();
                i += 1;
                loop {
                    match c.get(i) {
                        Some('"') if c.get(i + 1) == Some(&'"') => {
                            t.push('"');
                            i += 1;
                        }
                        Some('"') => break,
                        Some(x) => t.push(*x),
                        None => return Err("a text in it is not closed".into()),
                    }
                    i += 1;
                }
                if t.encode_utf16().count() > 255 {
                    return Err("a text in it is longer than the 255 letters that Excel takes there".into());
                }
                out.push(Tok::Text(t));
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '%' | '=' => out.push(Tok::Op(["+", "-", "*", "/", "^", "&", "%", "="].iter().find(|o| o.starts_with(x)).unwrap())),
            '<' | '>' => {
                let two = c.get(i + 1).filter(|n| **n == '=' || (x == '<' && **n == '>'));
                out.push(Tok::Op(match (x, two) {
                    ('<', Some('=')) => "<=",
                    ('<', Some(_)) => "<>",
                    ('<', None) => "<",
                    (_, Some(_)) => ">=",
                    _ => ">",
                }));
                i += two.is_some() as usize;
            }
            x if x.is_ascii_digit() || (x == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit)) => {
                let from = i;
                while c.get(i).is_some_and(|x| x.is_ascii_digit() || *x == '.') {
                    i += 1;
                }
                if matches!(c.get(i), Some('e' | 'E')) && (c.get(i + 1).is_some_and(char::is_ascii_digit) || (matches!(c.get(i + 1), Some('+' | '-')) && c.get(i + 2).is_some_and(char::is_ascii_digit))) {
                    i += 2;
                    while c.get(i).is_some_and(char::is_ascii_digit) {
                        i += 1;
                    }
                }
                let t: String = c[from..i].iter().collect();
                // (whole rows: 3:5)
                if c.get(i) == Some(&':') || c.get(i).is_some_and(|x| x.is_alphabetic()) {
                    return Err(format!("{t}... is neither a number nor a cell"));
                }
                // (Excel takes 15 digits of a number and makes the others 0)
                let (mut n, mut tail) = (0, false);
                let t: String = t.chars().map(|x| {
                    tail |= x.is_ascii_alphabetic();
                    n += (!tail && x.is_ascii_digit() && (n > 0 || x != '0')) as usize;
                    if n > 15 && !tail && x.is_ascii_digit() { '0' } else { x }
                }).collect();
                out.push(Tok::Num(t.parse().ok().filter(|n: &f64| *n < 9.99e307).ok_or(format!("{t} is no number Excel can hold"))?));
                continue;
            }
            '\'' => {
                let mut t = String::new();
                i += 1;
                // (a ' in the name is written twice)
                while c.get(i).is_some_and(|x| *x != '\'' || c.get(i + 1) == Some(&'\'')) {
                    t.push(c[i]);
                    i += 1 + (c[i] == '\'') as usize;
                }
                if c.get(i + 1) != Some(&'!') {
                    return Err("the name of a sheet in it is not closed".into());
                }
                i += 2;
                let from = i;
                while c.get(i).is_some_and(|x| x.is_ascii_alphanumeric() || matches!(x, '$' | ':')) {
                    i += 1;
                }
                out.push(Tok::Word(format!("{t}!{}", c[from..i].iter().collect::<String>())));
                continue;
            }
            x if x.is_alphabetic() || matches!(x, '_' | '$') => {
                let from = i;
                while c.get(i).is_some_and(|x| x.is_alphanumeric() || matches!(x, '_' | '$' | '.' | ':' | '!')) {
                    i += 1;
                }
                out.push(Tok::Word(c[from..i].iter().collect()));
                continue;
            }
            x => return Err(format!("'{x}' may not stand in it")),
        }
        i += 1;
    }
    Ok(out)
}
/// "B12", "$B$12" -> row and column from 0
fn place(s: &str) -> Option<(usize, usize)> {
    let s = s.strip_prefix('$').unwrap_or(s);
    let n = s.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (a, b) = s.split_at(n);
    let b = b.strip_prefix('$').unwrap_or(b);
    if n == 0 || n > 3 || b.is_empty() || b.len() > 7 || !b.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let col = a.bytes().fold(0usize, |c, b| c * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1);
    let row: usize = b.parse().ok()?;
    ((1..=1_048_576).contains(&row) && col <= 16_384).then(|| (row - 1, col - 1))
}
/// 0 -> "A", 27 -> "AB"
pub fn column(mut c: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            return s;
        }
        c = c / 26 - 1;
    }
}
struct Read {
    t: Vec<Tok>,
    i: usize,
    deep: usize,
    signs: usize,
}
impl Read {
    fn op(&mut self, l: &[&'static str]) -> Option<&'static str> {
        let o = if let Some(Tok::Op(o)) = self.t.get(self.i) { *l.iter().find(|x| *x == o)? } else { return None };
        self.i += 1;
        Some(o)
    }
    fn level(&mut self, n: usize) -> Result<Tree, String> {
        const L: [&[&str]; 5] = [&["=", "<>", "<=", ">=", "<", ">"], &["&"], &["+", "-"], &["*", "/"], &["^"]];
        if n == L.len() {
            return self.one();
        }
        let mut a = self.level(n + 1)?;
        while let Some(o) = self.op(L[n]) {
            self.signs += 1;
            if self.signs > 400 {
                return Err("it has too many parts: a SUM over cells says the same".into());
            }
            a = Tree::Two(o, Box::new(a), Box::new(self.level(n + 1)?));
        }
        Ok(a)
    }
    fn one(&mut self) -> Result<Tree, String> {
        // (Excel takes 64)
        self.deep += 1;
        if self.deep > 64 {
            return Err("it is nested too deep".into());
        }
        let r = self.value();
        self.deep -= 1;
        r
    }
    fn value(&mut self) -> Result<Tree, String> {
        if let Some(o) = self.op(&["-", "+"]) {
            let x = self.one()?;
            return Ok(if o == "-" { Tree::Minus(Box::new(x)) } else { x });
        }
        let t = self.t.get(self.i).cloned().ok_or("it ends too early")?;
        self.i += 1;
        let mut x = match t {
            Tok::Num(n) => Tree::Is(Val::Num(n)),
            Tok::Text(t) => Tree::Is(Val::Text(t)),
            Tok::Open => {
                let x = self.level(0)?;
                if self.t.get(self.i) != Some(&Tok::Close) {
                    return Err("a bracket is not closed".into());
                }
                self.i += 1;
                x
            }
            Tok::Word(w) if self.t.get(self.i) == Some(&Tok::Open) => {
                let mut name = w.to_uppercase();
                while let Some(r) = ["_XLFN.", "_XLWS."].iter().find_map(|m| name.strip_prefix(m)) {
                    name = r.to_string();
                }
                if SHUT.contains(&name.as_str()) {
                    return Err(format!("{name} is not allowed in a file made here"));
                }
                if SPREAD.contains(&name.as_str()) {
                    return Err(format!("{name} gives several cells at once, and in a file made here only the first would show: write a formula for each cell"));
                }
                let Some(&(_, least, most)) = ALL.get(name.as_str()) else {
                    return Err(format!("{} is no function that is put into a file here: they have their English names (SUM, AVERAGE, IF)", name.chars().take(60).collect::<String>()));
                };
                self.i += 1;
                let mut l = vec![];
                if self.t.get(self.i) == Some(&Tok::Close) {
                    self.i += 1;
                } else {
                    loop {
                        // (a value may be left out: IF(a,,b))
                        l.push(if matches!(self.t.get(self.i), Some(Tok::Comma | Tok::Close)) { Tree::Is(Val::Empty) } else { self.level(0)? });
                        self.i += 1;
                        match self.t.get(self.i - 1) {
                            Some(Tok::Comma) => {}
                            Some(Tok::Close) => break,
                            _ => return Err("a bracket is not closed".into()),
                        }
                    }
                }
                if !(least..=most).contains(&l.len()) {
                    return Err(format!("{name} takes {}, not {}", if least == most { least.to_string() } else if most > 200 { format!("{least} or more values") } else { format!("{least} to {most} values") }, l.len()));
                }
                if matches!(name.as_str(), "COUNTIFS") && l.len() % 2 == 1 || matches!(name.as_str(), "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS") && l.len() % 2 == 0 {
                    return Err(format!("{name} takes its conditions in pairs: cells, what is wanted"));
                }
                if let Some(i) = (0..l.len()).find(|i| wants_cells(&name, *i) && !matches!(l[*i], Tree::Ref(..)) && !matches!(&l[*i], Tree::Call(n, _) if n == "OFFSET" || n == "INDEX")) {
                    return Err(format!("value {} of {name} must be cells (A2:A9)", i + 1));
                }
                Tree::Call(name, l)
            }
            Tok::Word(w) => {
                let (sheet, r) = w.rsplit_once('!').map_or((None, w.as_str()), |(s, r)| (Some(s.to_string()), r));
                let ends: Vec<&str> = r.split(':').collect();
                match (ends.as_slice(), r.to_uppercase().as_str()) {
                    (_, "TRUE") if sheet.is_none() => Tree::Is(Val::Bool(true)),
                    (_, "FALSE") if sheet.is_none() => Tree::Is(Val::Bool(false)),
                    ([a], _) => match place(a) {
                        Some(p) => Tree::Ref(sheet, p, None, r.to_uppercase()),
                        None if sheet.is_none() && a.chars().all(|c| c.is_alphanumeric() || c == '_') => return Err(format!("{a} is neither a cell nor a function")),
                        None => return Err(format!("{r} is no cell")),
                    },
                    ([a, b], _) => match (place(a), place(b)) {
                        (Some(p), Some(q)) => Tree::Ref(sheet, (p.0.min(q.0), p.1.min(q.1)), Some((p.0.max(q.0), p.1.max(q.1))), r.to_uppercase()),
                        // whole columns: B:B
                        _ if [a, b].iter().all(|x| x.strip_prefix('$').unwrap_or(x).bytes().all(|c| c.is_ascii_alphabetic())) => {
                            let c = |s: &str| place(&format!("{s}1")).map(|p| p.1).ok_or(format!("{r} are no columns"));
                            let (a, b) = (c(a)?, c(b)?);
                            Tree::Ref(sheet, (0, a.min(b)), Some((1_048_575, a.max(b))), r.to_uppercase())
                        }
                        _ => return Err(format!("{r} is no range")),
                    },
                    _ => return Err(format!("{r} is no range")),
                }
            }
            Tok::Op(o) => return Err(format!("\"{o}\" stands where a value belongs")),
            Tok::Close => return Err("there is a bracket too many or a value too few".into()),
            Tok::Comma => return Err("there is a comma where a value belongs".into()),
        };
        while self.op(&["%"]).is_some() {
            x = Tree::Percent(Box::new(x));
        }
        Ok(x)
    }
}
/// "=SUM(B2:B9)" -> its tree, or why Excel would not take it
pub fn read(s: &str) -> Result<Tree, String> {
    let s = s.trim().strip_prefix('=').unwrap_or(s);
    if s.chars().count() > 8_000 {
        return Err("it is too long".into());
    }
    let mut r = Read { t: tokens(s)?, i: 0, deep: 0, signs: 0 };
    let t = r.level(0)?;
    if r.i < r.t.len() {
        return Err("something stands behind its end".into());
    }
    one_each(&t, false)?;
    // (in the file it can be longer than it was written: 1E14 has all its zeros there)
    if written(&t).encode_utf16().count() > 8_192 {
        return Err("it is too long".into());
    }
    Ok(t)
}
/// the formula as the file has it: English names, commas, marks before the newer functions
pub fn written(t: &Tree) -> String {
    // (in brackets where it is needed or could be: Excel shows them, and the sum is the one that was meant)
    let inner = |x: &Tree| if matches!(x, Tree::Two(..) | Tree::Minus(_)) { format!("({})", written(x)) } else { written(x) };
    match t {
        Tree::Is(Val::Num(n)) => written_num(*n),
        Tree::Is(Val::Text(s)) => format!("\"{}\"", s.replace('"', "\"\"")),
        Tree::Is(Val::Bool(b)) => if *b { "TRUE" } else { "FALSE" }.into(),
        Tree::Is(_) => String::new(),
        Tree::Ref(s, _, _, r) => {
            let s = s.as_ref().map(|s| if s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !s.starts_with(|c: char| c.is_ascii_digit()) && place(s).is_none() && !s.to_uppercase().trim_matches(|c: char| c == 'R' || c == 'C' || c.is_ascii_digit()).is_empty() { format!("{s}!") } else { format!("'{}'!", s.replace('\'', "''")) }).unwrap_or_default();
            format!("{s}{r}")
        }
        Tree::Minus(x) => format!("-{}", inner(x)),
        Tree::Percent(x) => format!("{}%", inner(x)),
        Tree::Two(o, a, b) => {
            let rank = |o: &str| ["=<><=>=", "&", "+-", "*/", "^"].iter().position(|l| l.contains(o)).unwrap_or(0);
            let side = |x: &Tree, right: bool| match x {
                Tree::Two(p, ..) if rank(p) > rank(o) || (rank(p) == rank(o) && !right && *o != "^") => written(x),
                _ => inner(x),
            };
            format!("{}{o}{}", side(a, false), side(b, true))
        }
        Tree::Call(n, l) => format!("{}{n}({})", if age(n) != Some(Age::Known) { "_xlfn." } else { "" }, l.iter().map(written).collect::<Vec<_>>().join(",")),
    }
}

/// a number as the file has it
pub fn written_num(n: f64) -> String {
    if n != 0.0 && !(1e-7..1e15).contains(&n.abs()) { format!("{n:E}") } else { format!("{n}") }
}
/// the sheets a formula names
pub fn sheets_of<'t>(t: &'t Tree, out: &mut Vec<&'t str>) {
    match t {
        Tree::Ref(Some(s), ..) => out.push(s),
        Tree::Minus(x) | Tree::Percent(x) => sheets_of(x, out),
        Tree::Two(_, a, b) => {
            sheets_of(a, out);
            sheets_of(b, out);
        }
        Tree::Call(_, l) => l.iter().for_each(|x| sheets_of(x, out)),
        _ => {}
    }
}
/// the functions in it that only newer versions of Excel know
pub fn newer(t: &Tree, out: &mut Vec<String>) {
    match t {
        Tree::Minus(x) | Tree::Percent(x) => newer(x, out),
        Tree::Two(_, a, b) => {
            newer(a, out);
            newer(b, out);
        }
        Tree::Call(n, l) => {
            if age(n) == Some(Age::Newer) && !out.contains(n) {
                out.push(n.clone());
            }
            l.iter().for_each(|x| newer(x, out));
        }
        _ => {}
    }
}
/// how the result is best shown, from how the cells look that it comes from: `of` gives the form of a cell.
/// Some(""): a plain number; None: nothing is known. "ratio": one of a kind divided by another of the same
pub fn form(t: &Tree, of: &dyn Fn(&Option<String>, (usize, usize)) -> Option<String>) -> Option<String> {
    let money = |f: &str| f.contains('"');
    match t {
        Tree::Is(_) => None,
        Tree::Ref(s, a, b, _) => {
            let end = b.map_or(a.0, |b| b.0.min(a.0 + 50));
            (a.0..=end).find_map(|r| of(s, (r, a.1)).filter(|f| !f.is_empty() || b.is_none()))
        }
        Tree::Minus(x) => form(x, of),
        Tree::Percent(_) => None,
        Tree::Two("*", a, b) => {
            let (a, b) = (form(a, of), form(b, of));
            let rank = |f: &Option<String>| f.as_ref().map_or(0, |f| if money(f) { 3 } else if f.contains('%') { 1 } else { 2 });
            if rank(&b) > rank(&a) { b } else { a }
        }
        Tree::Two("/", a, b) => match (form(a, of), form(b, of)) {
            (Some(a), Some(b)) if money(&a) == money(&b) => Some("ratio".into()),
            (Some(a), _) if a.contains('%') || money(&a) => Some(a),
            (None, None) => None,
            _ => Some("ratio".into()),
        },
        Tree::Two(op @ ("+" | "-"), a, b) => {
            let (a, b) = (form(a, of), form(b, of));
            // (from one day to another is a number of days)
            let day = |f: &Option<String>| f.as_ref().is_some_and(|f| f.contains("yy") && !money(f));
            if *op == "-" && day(&a) && day(&b) { Some(String::new()) } else { a.or(b) }
        }
        Tree::Two(..) => None,
        Tree::Call(n, l) => match n.as_str() {
            "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "ABS" | "IFERROR" => l.iter().find_map(|x| form(x, of)),
            "IF" => l.iter().skip(1).find_map(|x| form(x, of)),
            "SUMIF" | "AVERAGEIF" => l.last().and_then(|x| form(x, of)),
            "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => l.first().and_then(|x| form(x, of)),
            _ => None,
        },
    }
}

// ---------------------------------------------------------------- worked out
/// what is worked out here is a help, not the file: Excel does it anew. So it is given up where it could differ, or take long
pub struct Book<'a> {
    pub sheets: &'a [Sheet],
    known: RefCell<HashMap<(usize, usize, usize), Option<Val>>>,
    /// how many cells and letters may still be looked at
    left: Cell_<u64>,
    /// the larger of the two numbers that were added or taken away last
    big: Cell_<f64>,
    stop: &'a dyn Fn() -> bool,
}
/// how deep one cell may lead to the next, and brackets into each other
const DEEP: usize = 300;
const WORK: u64 = 30_000_000;
/// the longest text a cell can hold
const TEXT: usize = 32_767;
/// a part of a sheet: which one, its first row and column, how many of each
type Area = (usize, usize, usize, usize, usize);
/// what a cell must be to count (COUNTIF, SUMIFS): "<>done", ">=10%"
struct Want {
    op: &'static str,
    text: String,
    num: Option<f64>,
    /// was it given with a sign before it?
    sign: bool,
}
/// Excel compares and shows 15 digits: 0.1+0.2 is 0.3
fn fifteen(n: f64) -> f64 {
    format!("{n:.14e}").parse().unwrap_or(n)
}
/// a value as a text. None: its form is not certain
fn said(v: &Val) -> Option<String> {
    Some(match v {
        Val::Empty => String::new(),
        Val::Num(n) if *n == 0.0 => "0".into(),
        // (15 digits; one that would be longer than 20 signs with all its zeros is written with E, as in Excel 16)
        Val::Num(n) => {
            let n = fifteen(*n);
            let t = format!("{n}");
            if t.trim_start_matches('-').len() <= 20 {
                t
            } else {
                let t = format!("{n:E}");
                let (d, e) = t.split_once('E')?;
                let (sign, e) = e.strip_prefix('-').map_or(("+", e), |e| ("-", e));
                format!("{d}E{sign}{e:0>2}")
            }
        }
        Val::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Val::Text(t) => t.clone(),
        Val::Bad(b) => (*b).into(),
    })
}
/// a value as a number, or the mistake that it is. None: Excel may read the text as a number in a way that is not known here
fn num(v: Val) -> Option<Result<f64, Val>> {
    Some(match v {
        Val::Empty => Ok(0.0),
        Val::Num(n) => Ok(n),
        Val::Bool(b) => Ok(b as u8 as f64),
        Val::Text(t) => {
            let t = t.trim();
            if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b'-' || b == b'.') && t.len() < 16 && let Ok(n) = t.parse() {
                Ok(n)
            } else if t.contains(|c: char| c.is_ascii_digit()) || t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("false") {
                return None;
            } else {
                Err(Val::Bad("#VALUE!"))
            }
        }
        b => Err(b),
    })
}
fn right(r: f64) -> Val {
    // (+ 0.0: there is no zero below zero in Excel)
    if r.is_finite() { Val::Num(r + 0.0) } else { Val::Bad("#NUM!") }
}
/// what an addition gives in Excel where it is the last step of a cell or of a SUM: 0 when next to nothing is left of the larger of the
/// two numbers (0.1 + 0.2 - 0.3; tried in Excel 16)
fn last(sum: f64, big: f64) -> f64 {
    let power = |n: f64| (n.to_bits() >> 52 & 0x7ff) as i64;
    if sum != 0.0 && power(big) - power(sum) >= 50 { 0.0 } else { sum }
}
fn total(l: &[f64]) -> f64 {
    let Some((n, l)) = l.split_last() else { return 0.0 };
    let s = l.iter().sum::<f64>();
    last(s + n, s.abs().max(n.abs()))
}
/// a yes or no: a text is none, not even "5" (that "TRUE" is one depends on the language)
fn yes(v: Val) -> Option<Result<f64, Val>> {
    match &v {
        Val::Text(t) if ["true", "false"].contains(&t.to_lowercase().as_str()) => None,
        Val::Text(_) => Some(Err(Val::Bad("#VALUE!"))),
        _ => num(v),
    }
}
fn compare(o: &str, r: std::cmp::Ordering) -> bool {
    use std::cmp::Ordering::*;
    match o {
        "=" => r == Equal,
        "<>" => r != Equal,
        "<" => r == Less,
        ">" => r == Greater,
        "<=" => r != Greater,
        _ => r != Less,
    }
}
impl Want {
    /// None: it holds signs that stand for others, or is a mistake
    fn of(v: &Val) -> Option<Want> {
        let t = said(v).filter(|_| !matches!(v, Val::Bad(_)))?;
        let op = ["<>", "<=", ">=", "<", ">", "="].into_iter().find(|o| t.starts_with(o));
        let text = t[op.map_or(0, str::len)..].to_string();
        if text.contains(['*', '?', '~']) || (matches!(v, Val::Empty | Val::Bool(_))) || ["true", "false"].contains(&text.to_lowercase().as_str()) {
            return None;
        }
        let num = super::xlsx::number(&text).or_else(|| super::xlsx::date(&text)).map(|x| x.0);
        // (1,5 and 01.02.2026 are read as the language of the PC has it)
        if num.is_some() && (text.contains(',') || text.matches('.').count() > 1) {
            return None;
        }
        // (more or less than a word: by an order that depends on the language)
        if num.is_none() && matches!(op, Some("<" | ">" | "<=" | ">=")) {
            return None;
        }
        Some(Want { op: op.unwrap_or("="), text, num, sign: op.is_some() })
    }
    fn hit(&self, v: &Val) -> bool {
        let same = match (v, self.num) {
            (Val::Num(v), Some(w)) => return compare(self.op, fifteen(*v).total_cmp(&fifteen(w))),
            // (a number written as a text counts as that number, but only where the same is looked for)
            (Val::Text(t), Some(w)) => super::xlsx::number(t).is_some_and(|x| x.0 == w),
            // ("" finds what is empty or looks it, "=" only what is empty)
            (Val::Empty, None) => self.text.is_empty(),
            (Val::Text(t), None) if self.text.is_empty() => t.is_empty() && !self.sign,
            (Val::Text(t), None) => t.to_lowercase() == self.text.to_lowercase(),
            _ => false,
        };
        match self.op {
            "=" => same,
            "<>" => !same,
            _ => false,
        }
    }
}
impl<'a> Book<'a> {
    pub fn new(sheets: &'a [Sheet], stop: &'a dyn Fn() -> bool) -> Self {
        Book { sheets, known: Default::default(), left: Cell_::new(WORK), big: Cell_::new(0.0), stop }
    }
    /// n more cells or letters: is there still room for them?
    fn more(&self, n: u64) -> Option<()> {
        let l = self.left.get();
        self.left.set(if l < n || (l / 65_536 != (l - n) / 65_536 && (self.stop)()) { 0 } else { l - n });
        (self.left.get() > 0).then_some(())
    }
    /// what stands in a cell once it is worked out. None: it takes a function that is not known here
    pub fn at(&self, s: usize, r: usize, c: usize, deep: usize) -> Option<Val> {
        let t = match self.sheets[s].rows.get(r).and_then(|x| x.get(c)) {
            None => return Some(Val::Empty),
            Some(Cell::Is(v)) => {
                if let Val::Text(t) = v {
                    self.more(t.len() as u64)?;
                }
                return Some(v.clone());
            }
            Some(Cell::Sum(t)) => t,
        };
        if let Some(v) = self.known.borrow().get(&(s, r, c)) {
            if let Some(Val::Text(t)) = v {
                self.more(t.len() as u64)?;
            }
            return v.clone();
        }
        if deep > DEEP {
            return None;
        }
        // (one that comes back to itself: Excel calls it circular and shows 0)
        self.known.borrow_mut().insert((s, r, c), Some(Val::Bad("a circle")));
        let v = self.work(t, s, deep + 1).map(|v| match v {
            Val::Empty => Val::Num(0.0),
            // (0.1 + 0.2 - 0.3 is 0 in Excel, but only where the plus or minus comes last)
            Val::Num(n) if matches!(t, Tree::Two("+" | "-", ..)) => Val::Num(last(n, self.big.get())),
            v => v,
        });
        self.known.borrow_mut().insert((s, r, c), v.clone());
        v
    }
    fn area(&self, t: &Tree, s: usize) -> Option<Area> {
        let Tree::Ref(name, a, b, _) = t else { return None };
        let b = b.unwrap_or(*a);
        Some((self.sheet(name, s)?, a.0, a.1, b.0 - a.0 + 1, b.1 - a.1 + 1))
    }
    /// every value of a part of a formula, for functions that take ranges; true: it came from cells
    fn all(&self, t: &Tree, s: usize, deep: usize) -> Option<Vec<(Val, bool)>> {
        let Some((s, r0, c0, high, wide)) = self.area(t, s) else { return Some(vec![(self.work(t, s, deep + 1)?, false)]) };
        let rows = &self.sheets[s].rows;
        let mut out = vec![];
        for r in r0..rows.len().min(r0 + high) {
            self.more(1)?;
            for c in c0..rows[r].len().min(c0 + wide) {
                self.more(1)?;
                out.push((self.at(s, r, c, deep)?, true));
            }
        }
        Some(out)
    }
    fn sheet(&self, name: &Option<String>, s: usize) -> Option<usize> {
        name.as_ref().map_or(Some(s), |n| self.sheets.iter().position(|x| x.name.eq_ignore_ascii_case(n)))
    }
    fn work(&self, t: &Tree, s: usize, deep: usize) -> Option<Val> {
        self.more(1)?;
        if deep > DEEP {
            return None;
        }
        Some(match t {
            Tree::Is(v) => v.clone(),
            Tree::Ref(n, a, None, _) => self.at(self.sheet(n, s)?, a.0, a.1, deep)?,
            Tree::Ref(..) => return None,
            Tree::Minus(x) => num(self.work(x, s, deep + 1)?)?.map_or_else(|b| b, |n| Val::Num(0.0 - n)),
            Tree::Percent(x) => num(self.work(x, s, deep + 1)?)?.map_or_else(|b| b, |n| Val::Num(n / 100.0)),
            // (a+b+c+...: one after the other, not one in the other)
            Tree::Two(..) => {
                let (mut l, mut at) = (vec![], t);
                while let Tree::Two(o, a, b) = at {
                    l.push((*o, &**b));
                    at = a;
                }
                let mut v = self.work(at, s, deep + 1)?;
                for (o, b) in l.into_iter().rev() {
                    v = self.two(o, v, self.work(b, s, deep + 1)?)?;
                }
                v
            }
            Tree::Call(name, l) => return self.call(name, l, s, deep),
        })
    }
    fn two(&self, o: &str, a: Val, b: Val) -> Option<Val> {
        // (the first mistake is passed on; where it is about numbers, a word on the left is one as well and comes first)
        if !matches!(o, "+" | "-" | "*" | "/" | "^") && let Some(e) = [&a, &b].into_iter().find(|v| matches!(v, Val::Bad(_))) {
            return Some(e.clone());
        }
        Some(match o {
            "&" => self.text(said(&a)? + &said(&b)?)?,
            "=" | "<>" | "<" | ">" | "<=" | ">=" => {
                use std::cmp::Ordering::*;
                let blank = |v: Val, w: &Val| match (&v, w) {
                    (Val::Empty, Val::Text(_)) => Val::Text(String::new()),
                    (Val::Empty, Val::Bool(_)) => Val::Bool(false),
                    (Val::Empty, _) => Val::Num(0.0),
                    _ => v,
                };
                let (a, b) = (blank(a.clone(), &b), blank(b, &a));
                Val::Bool(compare(o, match (&a, &b) {
                    (Val::Num(x), Val::Num(y)) => fifteen(*x).partial_cmp(&fifteen(*y))?,
                    (Val::Text(x), Val::Text(y)) => {
                        let (x, y) = (x.to_lowercase(), y.to_lowercase());
                        // (which word comes first depends on the language once there is more in it than letters)
                        if x != y && !matches!(o, "=" | "<>") && !(x.clone() + &y).bytes().all(|b| b.is_ascii_alphanumeric()) {
                            return None;
                        }
                        x.cmp(&y)
                    }
                    (Val::Bool(x), Val::Bool(y)) => x.cmp(y),
                    // (numbers come before texts, texts before yes and no)
                    (Val::Num(_), _) | (Val::Text(_), Val::Bool(_)) => Less,
                    _ => Greater,
                }))
            }
            o => match (num(a)?, num(b)?) {
                (Ok(a), Ok(b)) => {
                    self.big.set(a.abs().max(b.abs()));
                    match o {
                    "+" => right(a + b),
                    "-" => right(a - b),
                    "*" => right(a * b),
                    "/" if b == 0.0 => Val::Bad("#DIV/0!"),
                    "/" => right(a / b),
                    _ if a == 0.0 && b == 0.0 => Val::Bad("#NUM!"),
                    _ if a == 0.0 && b < 0.0 => Val::Bad("#DIV/0!"),
                    // (Excel finds some roots of numbers below zero, and says #NUM! for others)
                    _ if a < 0.0 && b.fract() != 0.0 => return None,
                    // (Excel divides by the power: too small to be told from 0 is a division by it)
                    _ if b < 0.0 && a.powf(-b) == 0.0 => Val::Bad("#DIV/0!"),
                    _ => right(a.powf(b)),
                    }
                }
                (Err(e), _) | (_, Err(e)) => e,
            },
        })
    }
    /// a text put together: no longer than a cell can hold
    fn text(&self, t: String) -> Option<Val> {
        self.more(t.len() as u64)?;
        Some(if t.len() > TEXT && t.encode_utf16().count() > TEXT { Val::Bad("#VALUE!") } else { Val::Text(t) })
    }
    /// SUMIF and its kin: the values of `add` (or the cells themselves) where every condition holds, and how many cells held them
    fn picked(&self, add: Option<&Tree>, l: &[(&Tree, &Tree)], s: usize, deep: usize) -> Option<(Vec<Val>, usize)> {
        let mut on = vec![];
        for (cells, want) in l {
            on.push((self.area(cells, s)?, Want::of(&self.work(want, s, deep + 1)?)?));
        }
        let (high, wide) = (on[0].0.3, on[0].0.4);
        let add = match add {
            Some(t) => self.area(t, s)?,
            None => on[0].0,
        };
        // (cells of another shape: Excel has its own rules for these)
        if wide > 50 || on.iter().any(|x| (x.0.3, x.0.4) != (high, wide)) || (add.3, add.4) != (high, wide) {
            return None;
        }
        let used = |a: &Area| self.sheets[a.0].rows.len().saturating_sub(a.1).min(high);
        let rows = on.iter().map(|x| used(&x.0)).chain([used(&add)]).max().unwrap_or(0);
        let (mut out, mut n) = (vec![], 0);
        for r in 0..rows {
            for c in 0..wide {
                let mut hit = true;
                for (a, want) in &on {
                    self.more(1)?;
                    hit = hit && want.hit(&self.at(a.0, a.1 + r, a.2 + c, deep)?);
                }
                if hit {
                    n += 1;
                    out.push(self.at(add.0, add.1 + r, add.2 + c, deep)?);
                }
            }
        }
        // (below the table everything is empty)
        if on.iter().all(|x| x.1.hit(&Val::Empty)) {
            n += (high - rows) * wide;
        }
        Some((out, n))
    }
    fn call(&self, name: &str, l: &[Tree], s: usize, deep: usize) -> Option<Val> {
        let one = |i: usize| -> Option<Val> { self.work(l.get(i)?, s, deep + 1) };
        // the numbers among values, or the first mistake
        let only = |v: Vec<Val>| -> Result<Vec<f64>, Val> {
            let mut n = vec![];
            for v in v {
                match v {
                    Val::Num(x) => n.push(x),
                    Val::Bad(_) => return Err(v),
                    _ => {}
                }
            }
            Ok(n)
        };
        let mean = |n: &[f64]| if n.is_empty() { Val::Bad("#DIV/0!") } else { right(n.iter().sum::<f64>() / n.len() as f64) };
        let most = |n: &[f64], min: bool| Val::Num(if n.is_empty() { 0.0 } else if min { n.iter().copied().fold(f64::MAX, f64::min) } else { n.iter().copied().fold(f64::MIN, f64::max) });
        Some(match name {
            "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT" | "PRODUCT" | "MEDIAN" => {
                let mut n = vec![];
                for x in l {
                    for (v, cell) in self.all(x, s, deep)? {
                        match v {
                            Val::Num(v) => n.push(v),
                            _ if name == "COUNT" && cell => {}
                            Val::Bad(_) if name != "COUNT" => return Some(v),
                            // (words in cells do not count, words written into the formula do)
                            v if !cell && v != Val::Empty => match num(v)? {
                                Ok(v) => n.push(v),
                                Err(_) if name == "COUNT" => {}
                                Err(e) => return Some(e),
                            },
                            Val::Empty if !cell => return None,
                            _ => {}
                        }
                    }
                }
                match name {
                    "SUM" => right(total(&n)),
                    "COUNT" => Val::Num(n.len() as f64),
                    "AVERAGE" if n.is_empty() => mean(&n),
                    "AVERAGE" => right(total(&n) / n.len() as f64),
                    "PRODUCT" => right(if n.is_empty() { 0.0 } else { n.iter().product() }),
                    "MEDIAN" if n.is_empty() => Val::Bad("#NUM!"),
                    "MEDIAN" => {
                        n.sort_by(f64::total_cmp);
                        let m = n.len() / 2;
                        right(if n.len() % 2 == 1 { n[m] } else { (n[m - 1] + n[m]) / 2.0 })
                    }
                    _ => most(&n, name == "MIN"),
                }
            }
            "COUNTA" => {
                let mut n = 0;
                for x in l {
                    n += self.all(x, s, deep)?.iter().filter(|v| v.0 != Val::Empty || !v.1).count();
                }
                Val::Num(n as f64)
            }
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" => match (num(one(0)?)?, num(one(1)?)?) {
                (Ok(x), Ok(d)) => {
                    let d = d.trunc();
                    if d.abs() > 14.0 || x.abs() > 1e15 {
                        return None;
                    }
                    let p = 10f64.powi(d as i32);
                    // (2.675 is a little less than it looks: Excel rounds what is shown)
                    let y = x.abs() * p * (1.0 + f64::EPSILON * 2.0);
                    let y = match name {
                        "ROUND" => (y + 0.5).floor(),
                        "ROUNDUP" => (x.abs() * p * (1.0 - f64::EPSILON * 2.0)).ceil(),
                        _ => y.floor(),
                    };
                    right(fifteen(x.signum() * y / p))
                }
                (Err(e), _) | (_, Err(e)) => e,
            },
            "ABS" | "INT" | "SQRT" => match num(one(0)?)? {
                Ok(x) => match name {
                    "ABS" => Val::Num(x.abs()),
                    "INT" => Val::Num(fifteen(x).floor()),
                    _ => right(x.sqrt()),
                },
                Err(e) => e,
            },
            "IF" => match one(0)? {
                Val::Bad(b) => Val::Bad(b),
                c => match yes(c)? {
                    Ok(c) if c != 0.0 => one(1)?,
                    Ok(_) => if l.len() == 3 { one(2)? } else { Val::Bool(false) },
                    Err(e) => e,
                },
            },
            "IFERROR" => match one(0)? {
                Val::Bad(_) => one(1)?,
                v => v,
            },
            "NOT" => yes(one(0)?)?.map_or_else(|e| e, |v| Val::Bool(v == 0.0)),
            "AND" | "OR" => {
                let (mut r, mut some) = (name == "AND", false);
                for x in l {
                    for (v, cell) in self.all(x, s, deep)? {
                        match v {
                            Val::Text(_) | Val::Empty if cell => {}
                            Val::Text(_) | Val::Empty => return None,
                            v => match num(v)? {
                                Ok(v) => (r, some) = (if name == "AND" { r && v != 0.0 } else { r || v != 0.0 }, true),
                                Err(e) => return Some(e),
                            },
                        }
                    }
                }
                if some { Val::Bool(r) } else { Val::Bad("#VALUE!") }
            }
            "SUMIF" | "COUNTIF" | "AVERAGEIF" | "COUNTIFS" | "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => {
                let first = matches!(name, "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS");
                let add = if first { l.first() } else if name.starts_with("COUNT") { None } else { l.get(2) };
                let on: Vec<(&Tree, &Tree)> = if name.ends_with("IFS") { l[first as usize..].chunks_exact(2).map(|x| (&x[0], &x[1])).collect() } else { vec![(&l[0], &l[1])] };
                let (v, n) = self.picked(add, &on, s, deep)?;
                if name.starts_with("COUNT") {
                    return Some(Val::Num(n as f64));
                }
                match only(v) {
                    Err(e) => e,
                    Ok(n) => match name {
                        "SUMIF" | "SUMIFS" => right(n.iter().sum()),
                        "AVERAGEIF" | "AVERAGEIFS" => mean(&n),
                        _ => most(&n, name == "MINIFS"),
                    },
                }
            }
            "CONCATENATE" | "CONCAT" => {
                let mut t = String::new();
                for x in l {
                    if name == "CONCATENATE" && matches!(x, Tree::Ref(_, _, Some(_), _)) {
                        return None;
                    }
                    for (v, _) in self.all(x, s, deep)? {
                        if let Val::Bad(_) = v {
                            return Some(v);
                        }
                        t += &said(&v)?;
                        if t.len() > 4 * TEXT {
                            return Some(Val::Bad("#VALUE!"));
                        }
                    }
                }
                self.text(t)?
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn book(l: &[&[&str]]) -> Vec<Sheet> {
        let c = |s: &&str| if s.starts_with('=') { Cell::Sum(read(s).unwrap()) } else { Cell::Is(s.parse().map(Val::Num).unwrap_or(if s.is_empty() { Val::Empty } else { Val::Text(s.to_string()) })) };
        vec![Sheet { name: "Costs".into(), rows: l.iter().map(|r| r.iter().map(c).collect()).collect() }, Sheet { name: "My Sheet".into(), rows: vec![vec![Cell::Is(Val::Num(7.0))]] }]
    }
    #[test]
    fn sums_are_worked_out_as_excel_does() {
        let b = book(&[&["Item", "Pieces", "Price"], &["Oven", "2", "1250"], &["Mixer", "1", "480.5"], &["", "", ""], &["Oven", "3", "10"], &["bad", "", "=1/0"]]);
        for (f, want) in [
            ("=SUM(B2:B5)", "6"), ("=sum(C2;C3)", "1730.5"), ("=B2*C2+B3*C3", "2980.5"), ("=-2^2", "4"), ("=2^3^2", "64"), ("=10-4-3", "3"), ("=100/10/5", "2"), ("=5%*200", "10"), ("=(1+2)*3", "9"),
            ("=AVERAGE(C2:C5)", "580.1666666666666"), ("=COUNT(A1:C5)", "6"), ("=COUNTA(A1:A5)", "4"), ("=MAX(B:B)", "3"), ("=MIN(C2:C5)", "10"), ("=MEDIAN(C2:C5)", "480.5"), ("=ROUND(2.675,2)", "2.68"), ("=ROUND(-1.5,0)", "-2"), ("=ROUNDUP(1.21,1)", "1.3"), ("=ROUNDDOWN(1.29,1)", "1.2"),
            ("=IF(B2>1,\"many\",\"one\")", "many"), ("=IF(B3>1,1)", "FALSE"), ("=B2/B4", "#DIV/0!"), ("=IFERROR(B2/0,\"-\")", "-"), ("=A2+1", "#VALUE!"), ("=SUMIF(A2:A5,\"oven\",C2:C5)", "1260"), ("=COUNTIF(B2:B5,\">1\")", "2"), ("=A2&\" \"&B2", "Oven 2"), ("='My Sheet'!A1*2", "14"), ("=AND(B2>1,B3>1)", "FALSE"), ("=NOT(B2>5)", "TRUE"), ("=A2=\"OVEN\"", "TRUE"), ("=1.5E2+.5", "150.5"),
            // 15 digits, as Excel compares and shows them
            ("=SUM(0.1,0.2)=0.3", "TRUE"), ("=\"Total: \"&(0.1+0.2)", "Total: 0.3"), ("=\"a\"&1/3", "a0.333333333333333"), ("=INT(0.1*3*10)", "3"),
            // conditions: a share, a day, what is empty (also below the table), several at once; a mistake among them is passed on
            ("=COUNTIF(C2:C5,\">50%\")", "3"), ("=COUNTIF(A2:A9,\"\")", "4"), ("=COUNTIF(A2:A9,\"=\")", "4"), ("=COUNTIF(A2:A9,\"<>\")", "4"), ("=COUNTIF(A2:A9,\"<>oven\")", "6"), ("=COUNTIF(B2:B5,2)", "1"), ("=COUNTIF(B2:B5,\"<2027-01-01\")", "3"),
            ("=SUMIFS(C2:C5,A2:A5,\"Oven\",B2:B5,\">2\")", "10"), ("=COUNTIFS(A:A,\"oven\",B:B,\">=2\")", "2"), ("=MAXIFS(C2:C5,A2:A5,\"oven\")", "1250"), ("=AVERAGEIF(A2:A5,\"x\",C2:C5)", "#DIV/0!"), ("=SUMIF(A2:A6,\"bad\",C2:C6)", "#DIV/0!"), ("=SUMIF(A2:A6,\"oven\",C2:C6)", "1260"),
            ("=COUNT(\"x\",1)", "1"), ("=SUM(9E307,9E307,9E307)", "#NUM!"), ("=0^0", "#NUM!"), ("=AND(A2:A3)", "#VALUE!"), ("=SUM(B5:B2)", "6"), ("=SUM(B:A)", "6"), ("=IF(\"5\",1,2)", "#VALUE!"), ("=NOT(A2&1)", "#VALUE!"), ("=0.2^-46081", "#DIV/0!"), ("=A2*(1/0)", "#VALUE!"), ("=12345678901234567", "12345678901234500"), ("=0.0012345678901234567*1E3", "1.23456789012345"), ("=1/30000&\"\"", "3.33333333333333E-05"), ("=1/3000&\"\"", "0.000333333333333333"), ("=10^20&\"\"", "1E+20"), ("=2*10^19/3&\"\"", "6666666666666670000"), ("=SUM($B:A)", "6"),
            // no zero is below zero; the last step of a SUM makes 0 of next to nothing
            ("=SUM(B9:B12)", "0"), ("=-(B2-2)", "0"), ("=B4*-1", "0"), ("=SUMIF(A2:A5,\"none\",C2:C5)", "0"), ("=COUNTIF(D2:D5,\"<0\")", "0"), ("=ROUND(-0.2,0)", "0"),
            ("=SUM(0.1,0.2,-0.3)", "0"), ("=SUM(1.1,2.2,-3.3)", "0"), ("=SUM(1.1,2.2,-3.3,0)", "0.0000000000000004440892098500626"), ("=SUMIF(A2:A3,\"x\")", "0"), ("=AVERAGE(0.1,0.2,-0.3)", "0"), ("=SUM(4.1,-4,-0.1)", "-0.0000000000000003608224830031759"), ("=IF(0.1+0.2-0.3=0,\"ok\",\"off\")", "off"),
        ] {
            let v = Book::new(&b, &|| false).work(&read(f).unwrap(), 0, 0);
            let s = match v { Some(Val::Num(n)) => n.to_string(), Some(Val::Text(t)) => t, Some(Val::Bool(b)) => b.to_string().to_uppercase(), Some(Val::Bad(b)) => b.into(), v => format!("{v:?}") };
            assert_eq!(s, want, "{f}");
        }
        // what is not known here is said to be so, and one that goes in a circle ends
        // (nor what Excel may read another way: words in an order of their own, texts that look like numbers, signs that stand for others)
        for f in ["=VLOOKUP(A2,A1:C5,3,FALSE)", "=\"a-b\"<\"ab\"", "=\"1,250\"+1", "=COUNTIF(A2:A5,\"O*\")", "=SUMIF(A2:A5,\"oven\",C2:C4)", "=COUNTIF(A2:A5,B4)", "=(-8)^(1/3)", "=COUNTIF(B2:B5,\"<01.02.2026\")", "=COUNTIF(B2:B5,\">1,5\")"] {
            assert_eq!(Book::new(&b, &|| false).work(&read(f).unwrap(), 0, 0), None, "{f}");
        }
        let c = book(&[&["=B1", "=A1+1"]]);
        assert!(matches!(Book::new(&c, &|| false).at(0, 0, 0, 0), Some(Val::Bad("a circle"))));
        let long: Vec<Vec<String>> = (0..5000).map(|i| vec![if i == 0 { "1".into() } else { format!("=A{i}+1") }]).collect();
        let l: Vec<Vec<&str>> = long.iter().map(|r| r.iter().map(|s| s.as_str()).collect()).collect();
        let l = book(&l.iter().map(|r| r.as_slice()).collect::<Vec<_>>());
        let b = Book::new(&l, &|| false);
        // (from the top, as the file is written)
        assert_eq!((0..5000).map(|r| b.at(0, r, 0, 0)).last().unwrap(), Some(Val::Num(5000.0)));
    }
    #[test]
    fn days_between_two_dates_are_no_date() {
        let of = |_: &Option<String>, p: (usize, usize)| Some(["yyyy\\-mm\\-dd", "dd\\.mm\\.yyyy", ""][p.1].to_string());
        let f = |t: &str| form(&read(t).unwrap(), &of);
        assert_eq!((f("B2-A2"), f("A2+C2"), f("A2-C2")), (Some(String::new()), Some("yyyy\\-mm\\-dd".into()), Some("yyyy\\-mm\\-dd".into())));
    }
    #[test]
    fn a_formula_is_written_as_the_file_wants_it() {
        for (f, want) in [("=sum( b2 : b9 )", ""), ("=sum(b2:b9)", "SUM(B2:B9)"), ("=IF(a1>1;\"a \"\"b\"\"\";-3)", "IF(A1>1,\"a \"\"b\"\"\",-3)"), ("=(1+2)*3-(4-5)", "(1+2)*3-(4-5)"), ("=2^(3^2)", "2^(3^2)"), ("=(-2)^2", "(-2)^2"), ("=XLOOKUP(A1,B:B,C:C)", "_xlfn.XLOOKUP(A1,B:B,C:C)"), ("=_xlfn.stdev.s(A1:A2)", "_xlfn.STDEV.S(A1:A2)"), ("=IFNA(A1,0)+DAYS(A2,A1)", "_xlfn.IFNA(A1,0)+_xlfn.DAYS(A2,A1)"), ("=RANK.EQ(A1,A1:A9)", "_xlfn.RANK.EQ(A1,A1:A9)"), ("=NETWORKDAYS.INTL(A1,A2)", "NETWORKDAYS.INTL(A1,A2)"),
            ("=SUMPRODUCT((A2:A9=\"x\")*B2:B9)", "SUMPRODUCT((A2:A9=\"x\")*B2:B9)"), ("='O''Brien'!A1", "'O''Brien'!A1"), ("=1E300*2", "1E300*2"), ("=0.00000001", "1E-8"), ("=1e15", "1E15"), ("=$b$2:c$3", ""), ("=SUM($b2:c$3)", "SUM($B2:C$3)"), ("='My Sheet'!$A$1+Costs!B2", "'My Sheet'!$A$1+Costs!B2"), ("=A1/B1/C1", "A1/B1/C1"), ("=A1/(B1/C1)", "A1/(B1/C1)"), ("=10%", "10%"), ("=TODAY()", "TODAY()")] {
            assert_eq!(read(f).map(|t| written(&t)).unwrap_or_default(), want, "{f}");
        }
    }
    #[test]
    fn what_would_break_the_file_or_call_elsewhere_is_no_formula() {
        for f in ["=SUM(B2:B9", "=SUM(B2:B9))", "=1+", "=*2", "=\"a", "=A1 B1", "=[Book2]Sheet1!A1", "=cmd|'/c calc'!A1", "=WEBSERVICE(\"http://a\")", "=hyperlink(\"file:///c:/x\")", "=_xlfn.WEBSERVICE(\"a\")", "=SUMME(A1", "=Prix*2", "=1,2", "={1,2}", "=A1:B", "=ZZZZ1", "=A0", "=@A1", "=#REF!", "='C:\\x\\[a.xlsx]S'!A1:zz!", "=(((", "=",
            // under other names, by a list of what may stand there, not of what may not
            "=_xlws._xlfn.WEBSERVICE(\"a\")", "=_xlfn._xlws._xlfn._xlws.webservice(\"a\")", "=STOCKHISTORY(\"a\",1)", "=TRANSLATE(\"a\")", "=CUBEVALUE(\"a\")", "=IMPORTDATA(\"a\")", "=IMPORTXML(\"a\",\"b\")", "=PY(\"a\")", "=_xll.x(1)", "=INDIRECT(\"a\")", "=GETPIVOTDATA(\"a\",A1)",
            // what Excel calls damage: signs in the wrong place, numbers without end, too many or too few values, a number where cells belong
            "=B2$*C2", "=$$A1", "=A$$1", "=A1$", "=1e999", "=9.9999e307", "=ROUND(B2)", "=ROUND(1,2,3)", "=TODAY(1)", "=PI(3)", "=IF(1)", "=COUNTIF(5,1)", "=COUNTIFS(A1:A2,1,A3:A4)", "=SUMIFS(A1:A2,B1:B2)", "=A2:$:3", "='S'!A1!B2",
            // only the first of many values would show
            "=A1:A3", "=A1:A3*2", "=SUM(A1:A3*B1:B3)", "=FILTER(A1:A3,B1:B3)", "=UNIQUE(A1:A3)", "=IF(A1:A3>1,1,0)"] {
            assert!(read(f).is_err(), "{f} {:?}", read(f));
        }
        assert!(read(&format!("={}1{}", "(".repeat(5000), ")".repeat(5000))).is_err() && read(&format!("={}1", "-".repeat(3000))).is_err() && read(&format!("={}1", "-".repeat(50))).is_ok());
        assert!(read(&format!("=A1{}", "+1".repeat(3000))).is_err() && read(&format!("=A1{}", "+1".repeat(390))).is_ok());
    }
    /// a small table could otherwise end the app (its memory, its stack) or keep it busy for hours. On the small stack that a tool's thread has
    #[test]
    fn a_small_table_cannot_take_everything() {
        let t0 = std::time::Instant::now();
        let run = |rows: Vec<Vec<String>>| {
            let l: Vec<Vec<&str>> = rows.iter().map(|r| r.iter().map(|s| s.as_str()).collect()).collect();
            let l = book(&l.iter().map(|r| r.as_slice()).collect::<Vec<_>>());
            let b = Book::new(&l, &|| false);
            (0..rows.len()).map(|r| b.at(0, r, 0, 0)).collect::<Vec<_>>()
        };
        // a text that doubles in every row
        let l = run((0..60).map(|i| vec![if i == 0 { "abcdefgh".into() } else { format!("=A{i}&A{i}") }]).collect());
        assert!(matches!(&l[11], Some(Val::Text(t)) if t.len() == 16_384) && l[13] == Some(Val::Bad("#VALUE!")) && l[59] == l[13]);
        // very many long texts
        let l = run((0..30_000).map(|i| vec![if i == 0 { "a".repeat(30_000) } else { format!("=A$1&{i}") }]).collect());
        assert!(matches!(l[5], Some(Val::Text(_))) && l[29_999].is_none());
        // each cell leads to the next, with brackets in brackets, and long sums; first the one that needs all others
        let l = run((0..4_000).map(|i| vec![format!("=SUM(ROUND(IF(A{0}>0,(A{0}+1),IFERROR(A{0},0)),2),1){1}", i + 2, "+1".repeat(300))]).collect());
        assert_eq!(l.len(), 4_000);
        // every cell adds up all of them
        let l = run((0..40_000).map(|_| vec!["1".into(), "=SUM(A:A)".into()]).collect());
        assert_eq!(l.len(), 40_000);
        let l = run((0..40_000).map(|_| vec!["=SUM(B:B)".into(), "1".into()]).collect());
        assert!(l[0] == Some(Val::Num(40_000.0)) && l[39_999].is_none());
        let l = run((0..40_000).map(|_| vec!["=COUNTIFS(B:B,1,B:B,\">0\")".into(), "1".into()]).collect());
        assert!(l[0] == Some(Val::Num(40_000.0)) && l[39_999].is_none());
        assert!(t0.elapsed().as_secs() < 60, "{:?}", t0.elapsed());
        // and it ends when it is told to
        let l = book(&[&["=SUM(A:A)"]]);
        assert!(Book::new(&l, &|| true).more(70_000).is_none() && Book::new(&l, &|| false).more(70_000).is_some());
    }
}
